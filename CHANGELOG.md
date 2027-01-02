# Changelog

The full release notes before 0.32 are readable with `git show e304d13b:README.md`.

## 0.85.10

- `workflows.work_stages.<profile>.for_repositories` narrows the works a profile's `work_kinds` activates it for to those that name one of these repositories.
- The guides say what happens to a review round past the cap since 0.85.5: it is recorded with a warning, and the merge, a delegated approval and shipping wait for the decision of a person.

## 0.85.9 (2027-01-02)

Show where the design and what is built do not go together, and let a work that only wrote the design close on its text.

### Added

- `canon items list` says of each section of the source `design` how far it is built beside what is written of it: `built`, `partly_built`, `in_work`, `text_first` (written, not built yet) or `unchecked`. `--out-of-step` lists the sections that do not go together with what is built, among them those whose text changed since they were built, and those whose code changed since a survey found them built while their text did not. It is computed from the works, surveys, lines and commits there are: nobody records anything for it, and it refuses nothing.
- `canon board` counts the same under `design` and lists those sections, and the repository's board page has a section `Design and build` with the numbers and the list.
- An entry of `require_receipt_schema_by_actor` takes `hold_schemas`: further schemas with which the actor may hold the stage, without being able to seal one of them (#565). Where every actor of a stage has an entry, another allowed actor can now hold and hand on a work the first one sealed. A canon older than 0.85.9 refuses a `canon.yaml` with this member: upgrade every checkout and the server first.
- `canon works hand` warns (`WORK_NEXT_STAGE_RECEIPT`) when the stage after the one handed into will ask for a receipt the work has not sealed. Handing into the stage `build`, and `canon workflows done` of the step `build`, warn (`WORKFLOW_BUILD_EARLY`) while steps that lead to it are unfinished. Nothing is refused.
- `canon-server`: GitHub's merge queue can require the check `canon`. The commit GitHub's queue makes for a pull request gets the verdict of that pull request, judged at that commit; a queue branch somebody else pushes gets none. Turn on the rule `Only merge non-failing pull requests` with it.
- `canon-server`: the request log says with `kept` whether the answer of `works.get` came from what the server had kept.
- `canon works open`: a refused stage assignment names every owner that does not fit, not the first alone.

### Changed

- A finished work that delivered only text no longer makes a section of the source `design` `built`: a `build` or a `fix` that delivered its code does, its scenarios, or a survey with a proof. A milestone that counted such a section as built counts it as left. Items of other sources are built by a documentation as before.
- `canon works close` no longer asks a `documentation` work on a section of the design for a started workflow.
- `canon reviews brief` refuses a round above the highest one while the brief is the text that round read (`REVIEW_ROUND_CONFLICT`, reason `SAME_TEXT`), unless `--escalation` names a decision. A verdict corrected on the same text is recorded again at the same round, so it no longer uses up a round of `max_rounds`.

### Fixed

- `canon works close` in a repository of records alone (`without_code`) closes a work that names no repository and delivers no code without a started workflow, with `workflowUnstarted: true` and a warning that says so (#573). Code of which nobody can tell where it is still asks for one.
- `canon-server`: `canon evidence add-all --from-ci` from a job that signed in with its GitHub identity needs no `--workflow` and `--step` under `workflows.required: true`: a run of the whole suite was made in no step of one change, and such a repository refused it. Every other record still needs them.
- A feature file with no scenario yet no longer stops its spec root (#572): `canon inventory sync` leaves it out and names it, and `canon gate check` fails for the change that holds it alone and warns otherwise. In a checkout without the history (`fetch-depth: 1`) the gate cannot tell whose it is and fails. A file that lost the scenarios it had is refused as before. A gate that fails over a stale index names the files that stop it.

### Rollback

- Records and the database keep their form. To roll back `canon-server`, pin the `0.85.8` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.8`.

## 0.85.8 (2027-01-02)

Let a merged pull request move the directives of its work, as 0.83 meant to. This release also carries everything of 0.85.7, which was never published.

### Fixed

- `canon-server`: when a pull request is merged, the directives of the work that names its branch as `<owner>/<name>:<branch>` advance to `merged`. Works declare branches in that form, and the server compared the bare branch name only, so no directive ever advanced by its branch. Only an open work with one branch counts, the branch of a fork is not taken for one of the repository, and nothing advances when the directives cannot be read.
- `canon docs check`: a `supersedes` cell that narrows a ground to a part (`ADR-002: the limit check only`) no longer marks every other row that cites the ground as superseded (#568).

### Rollback

- Records and the database keep their form. To roll back `canon-server`, pin the `0.85.6` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.6`.

## 0.85.7 (2027-01-02)

Make a list of works cost what it shows, and let two kinds of finished or approved work go on that a server refused.

### Changed

- `canon works list` reads the events of the works it may show, and no longer those of every work of the repository. Without a question that only the events answer (such as `--ready` or `--for-repository`), it reads one page; `--mine`, `--item` and `--directive` leave out the other works before reading. The answers stay the same.
- The `version` of a work in `canon works list` no longer changes with every release of canon. It changes when `canon works get` shows something else of the work, so a board that compares it does not read every work again after an upgrade. It changes once more for every work with this release.

### Fixed

- `canon works claim` and `canon works check-dispatch` accept a receipt of the stage's own `require_receipt_schema` from every allowed actor, also from one with an entry in `require_receipt_schema_by_actor` (#565). A receipt of another actor's schema is refused as before, also when a later pattern fits the actor too.
- `canon works close` in a repository of records alone (`without_code`) asks for a started workflow only when a repository the work is delivered in sets `workflows.required: true` (#566). When none that the caller may read on the server does, the work closes with `workflowUnstarted: true` and a warning that names them. Code whose repository canon cannot tell still asks for one, and the address of a commit on github.com now names its repository.

### Rollback

- Records and the database keep their form. To roll back `canon-server`, pin the `0.85.6` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.6`.

## 0.85.6 (2027-01-02)

Stop every read about works on a server from looking at every work file again. This release also carries everything of 0.85.5, which was never published.

### Fixed

- `canon-server`: `works get`, `works list` and the other reads that judge from works no longer list the names, sizes and times of all work files of the repository when the server knows that its database holds the records and the code as they are. Before, each read paid for the whole repository, so a server with many works and many sessions kept several processors busy. While a write is read into the database, and for a read at another commit, the files are still looked at, so no answer is older than it was.
- The list of reasons in the test of `DELEGATION_REQUIRED` names `REVIEW_ROUND_CAP`, which 0.85.5 added. The missing line kept 0.85.5 from being published.

### Rollback

- Records and the database keep their form. To roll back `canon-server`, pin the `0.85.4` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.4`.

## 0.85.5 (2027-01-02)

Honor adopted subject workflow waivers in retrospective gate checks, satisfy older workflow version steps strictly when a completed newer version settles the same step IDs, allow recording over-cap review rounds and findings while blocking progression until escalated or approved by a human, scope `--one-pr` trigger waivers explicitly via `--pull-request` (including in server mode), and support append-only directive detachment on `canon works align`.

### Added

- `canon workflows waive --one-pr --pull-request <PR>`: accept an explicit pull request scope (`waived_pr`) on one-PR trigger waivers so `canon gate check --diff --pull-request` and server-mode GitHub checks match the named pull request strictly without leaking to other pull requests. In server mode, `--one-pr` now requires `--pull-request`.
- `canon works align <id> --remove-directive <id> --reason <text>`: append-only directive detachment on open and closed works that preserves existing `milestones` and `off_roadmap` bindings and updates `works get`, `works list --directive`, and the SQLite works index.

### Fixed

- Retrospective `canon gate check` (`crates/canon-cli/src/workflow/commands/completion.rs`, `gate.rs`): honor exact `(class, subject)` `status_override.waived` entries on active `adopted` subjects linked to a shared change without relaxing `--change`, `--diff`, or `verifying -> shipped` checks.
- Workflow version supersession (`crates/canon-cli/src/workflow/commands/completion.rs`): when a change completes a newer version of the same workflow family, clear incomplete steps of an older version only for step IDs actually settled by the completed newer version; any unmapped step remains blocking.
- Review round cap write vs. progression split (`crates/canon-cli/src/round_cap.rs`, `delegation/check.rs`, `crates/canon-gate/src/review_round_cap.rs`): allow `canon reviews brief` and `canon findings create` to record rounds past `review-rounds.max_rounds` with a `REVIEW_ROUND_OVER_CAP` warning (still refusing backward rounds), while enforcing the cap on `canon gate check`, `canon briefs approve --delegated` (`DELEGATION_REQUIRED` / `REVIEW_ROUND_CAP`), and `canon subjects move --to shipped`. Direct human `canon briefs approve` covers plan-stage over-cap rounds recorded at or before approval; code-stage over-cap rounds still require `--escalation`.

### Rollback

- Ledger records remain append-only and backward-compatible for reads (`waived_pr`, `remove_directives`, and `remove_directives_reason` are additive optional fields). To roll back `canon-server`, pin `0.85.4` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.4`.

## 0.85.4 (2027-01-02)

Embed estimation calibration directly into `canon board` and `/web/api/board`, automatically measure direct active duration and token actuals from read-only ClickHouse gateway request logs on `works.close`, unify plan-vs-actual burn-up and calibration views into the single tracking dashboard screen, and include `canon docs number` with its `unchanged` idempotency report.

### Added

- `canon board` & `/web/api/board`: embed per-class estimation calibration (`calibration`), milestone on-time/delay/missing-estimate rollups (`milestones`), open unestimated work alerts (`alerts.unestimatedOpen`), and item-counted milestone completion timestamps (`doneAt`), including cross-repository `for:` calibration aggregation. Default portfolio web board window is `7d` (`?since=7d`).
- `canon-server` ClickHouse actuals reader (`crates/canon-server/src/actuals.rs`, `config.rs`, `deploy/chart/canon-remote`): optional read-only `settings.actuals` + `secrets.actuals` configuration that queries explicit gateway request-log columns on `works.close`, merges contiguous active intervals (gap <= 5 min), records conserved `tokensIn` / `tokensTotal` with `attributionMethod: "direct"`, omits actuals on zero matched rows, and fails open on telemetry unavailability.
- `packages/dashboard`: add `PlanActualOverview` (planned vs. actual burn-up chart, milestone progress cards, unestimated work count in the open-works KPI card) and `CalibrationSection` (work kind, status, scale factor, paired/direct sample counts, active p50, flow efficiency, and tokens p50) to the single tracking screen without exposing monetary cost or ranking owners.
- `canon docs number` (`#559`, `#560`): automatic `TBR-NN` numbering, tracking table generation, and `unchanged` idempotency field.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, remove `settings.actuals` / `secrets.actuals` if desired and pin `0.85.3` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.3`.

## 0.85.3 (2027-01-01)

Restore the bound `report.dashboard.24` test case names in `packages/dashboard/test/design.test.ts` while adding a separate `--strict` regression test so `canon gate check` passes with zero `stale-evidence` violations, and re-bless release metadata and conformance expectations for `0.85.3` (publishing all `0.85.1`–`0.85.3` fixes together: parallel check-run workers, fail-open directive verifier, warm cross-repo works snapshot serving, pre-cutoff `works_since` earliest-activity timestamp, and strict dashboard `rhei lint`).

### Fixed

- `packages/dashboard/test/design.test.ts`: preserve the bound `report.dashboard.24` test names (`the dashboard's sources have no colour of their own` and `a dash only warns`) alongside a dedicated `report.dashboard.24 a dash fails under --strict` test so `canon gate check` stays clean.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.85.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.0`.

## 0.85.2 (2027-01-01)

Keep serving the last committed cross-repository works snapshot during background re-indexing on `Others::AsHeld` reads, and determine `workflows.works_since` pre-cutoff eligibility from the earliest recorded activity of a change even after it is re-adopted into a new subject.

### Fixed

- `canon-server` cross-repository snapshot serving (`crates/canon-server/src/works.rs`): track whether a repository has completed at least one successful `works-index` (`Reading::indexed`), clear `held` and schedule background re-indexing atomically under a single lock in `Works::moved`, and keep serving the previously committed SQLite snapshot on `Others::AsHeld` reads (`milestones.list`, `milestones.get`, `works.get`, `works.list`, `board`, `graph.audit`) while a warm background re-index is running instead of reporting `notRead: "the server is reading it"` and flipping milestones to `state: "unknown"`. Cold starts (never indexed) and failed reads still honestly report `notRead`, and `Others::Awaited` write paths still await fresh indexing.
- `canon subjects move <id> --to adopted --override-reason` (`crates/canon-cli/src/workflow/commands/completion.rs`): compute `change_created_at` for `workflows.works_since` pre-cutoff eligibility as the minimum timestamp across `changes`, workflow `events`, `reviews`, and `findings` rather than short-circuiting on the latest active `Change` record, so pre-cutoff changes re-adopted into a new or split subject after `works_since` retain pre-cutoff waiver eligibility.
- `packages/dashboard`: enforce strict `rhei lint` (`--strict`, zero warnings) in `packages/dashboard` check scripts and tests (merged on `main` via `#556`).
- Conformance corpus (`conformance/cases/`): re-bless expectations for `0.85.2` (superseding untagged/unpublished `0.85.1` whose conformance stamp remained on `0.85.0`).

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.85.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.0`.

## 0.85.1 (2027-01-01)

Parallelize `canon-server` GitHub check-run workers across repositories while preserving per-repository serialization, and make the external directive verifier fail open with an explicit unverified marker when the upstream verifier is unavailable.

### Changed

- `canon-server` GitHub check-run worker (`crates/canon-server/src/checks/`): run a bounded worker pool (`2..=8` threads, scaled to available CPU cores) with per-repository `busy` serialization and lock-free GitHub API pacing so slow gate judgments or write bursts in one repository never starve check-run updates for other repositories.
- External directive verifier (`CANON_DIRECTIVE_VERIFIER` / `directives.verifier`): refuse opening only on definite absence (`DIRECTIVE_NOT_FOUND` on HTTP 404/410 or registry/file miss, and `DIRECTIVE_PART_NOT_FOUND` when a numbered sub-part does not exist) or security-boundary violations; when the verifier cannot answer (HTTP 401/5xx, timeout, network error, missing metadata, or unreadable file), open the work, record `unverified_directives` on `WorkOpening` (surfaced as `unverifiedDirectives` on `canon works open`, `works describe`, and `works get`), and emit a `DIRECTIVE_UNVERIFIED` warning.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.85.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.85.0`.

## 0.85.0 (2027-01-01)

Add retroactive workflow step detection and per-step policies (`follow-up`, `require-approval`, `disallow`), mechanical work-order authorization (`require_work_order`), fail-closed external directive and sub-part verification (`directives.verifier` / `CANON_DIRECTIVE_VERIFIER`), external approval verification for trigger waivers and stage receipts (`workflows.approval_verifier` / `require_approval_ref` / `CANON_APPROVAL_VERIFIER`), stricter policy approval state tracking and stdout-committed remote idempotency handling, removal of the `prose.ai-vocabulary` rule, consistent governing-change filtering on `--to adopted`, and honoring `status_override.waived` prerequisites during workflow-tagged evidence writes on settled subjects.

### Added

- Workflow step `retroactive` policy (`follow-up`, `require-approval`, `disallow`) and `canon workflows done --retroactive [--rationale <TEXT>]`: automatically detect retroactive step recordings (explicit `--retroactive`, downstream steps already settled, or non-terminal steps recorded after change evidence exists), emit `WORKFLOW_STEP_RETROACTIVE` warnings or refuse under `disallow`/`require-approval`, track unverified retroactive steps in `canon workflows status` (`retroactiveFollowUps`), and clear them upon independent `canon workflows verify --result pass`.
- `canon.yaml` `workflows.work_stages.<profile>.require_work_order` and `stages[].require_work_order` with `--commissioned-by <ACTOR>` and `--order-ref <REF>` on `canon works open`, `works describe`, and `works hand`: enforce `allowed_commissioners`, `forbid_self_commission`, `require_ref`, and optional Draft 2020-12 JSON Schema validation (`require_schema`), returning `WORK_ORDER_REQUIRED` or `WORK_ORDER_INVALID` on refusal.
- `canon.yaml` `directives.verifier` and `CANON_DIRECTIVE_VERIFIER`: verify directive and numbered sub-part (`<id>/<part>`) existence on `canon works open` and `works describe` against `registry`, repository-relative `file:<path>`, `http(s)://`, or operator-configured local verifier commands; fail closed with `UPSTREAM_UNAVAILABLE` when unreachable and distinguish `DIRECTIVE_NOT_FOUND` from `DIRECTIVE_PART_NOT_FOUND`.
- `canon.yaml` `workflows.approval_verifier`, `workflows.triggers[].require_approval_ref`, `workflows.work_stages.<profile>.stages[].approval_verifier`, `CANON_APPROVAL_VERIFIER`, and `canon workflows waive --approval-ref <REF>`: require and externally verify approval references on trigger waivers and stage hand-over receipts (`APPROVAL_INVALID`, `WORK_STAGE_RECEIPT_INVALID`, `UPSTREAM_UNAVAILABLE`) and surface `approvalRef` in `canon workflows status`.

### Changed

- Policy approval loading: when the ledger already contains a `PolicyAssignment` preservation event for the repository but `.canon/policy.approval.json` is missing, report the approval file as unreadable (`POLICY_APPROVAL_CORRUPT`) rather than treating the policy as never approved.
- Remote idempotency key lifecycle: defer clearing local pending idempotency keys until after stdout output commits, and hold batch write keys until the entire batch finishes printing.
- `canon briefs check` and `canon gate check`: remove the `prose.ai-vocabulary` brief prose rule.

### Fixed

- `canon subjects move <id> --to adopted`: filter governed changes through `brief::governing` consistently with `shipped` and reopen transitions so unreferenced pending draft changes do not block adoption.
- `canon evidence add` / `evidence add-all --workflow <wf> --step <step>`: honor workflow prerequisite steps already recorded in an active `adopted` or `shipped` subject's `status_override.waived` list so stale evidence can be refreshed without `WORKFLOW_STEP_OUT_OF_ORDER`.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.84.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.84.0`.

## 0.84.0 (2027-01-01)

Add the `fix` change kind (`--change-kind fix` and `.canon/policy.yaml` `delegation.kinds: [fix]`), automatic pull-request diff resolution with fail-closed `workflows.triggers` evaluation on `canon gate check --pull-request`, resilient batch `canon directives list <id>...` reporting unregistered IDs in `notFound`, non-empty plus optional Draft 2020-12 JSON Schema validation for prior-art receipts (`require_prior_art_receipt_schema`), actor-scoped stage receipt schemas (`require_receipt_schema_by_actor`), and human-approved `--allow-unshipped` workflow closure (`canon workflows close --allow-unshipped`).

### Added

- `canon changes create --change-kind fix`: create a concise bugfix brief skeleton (`Problem`, `Fix`, `Verification`, `Touches`) without mandatory feature user-flow (`F1`/`F2`) boilerplate, validated by `canon briefs check` (`brief.fix-empty`) and supported across evidence, review, gate, and ship lifecycles.
- `.canon/policy.yaml` `delegation.kinds`: accept `fix` alongside `feature` and `chore`, enabling policies to delegate bugfix changes (`kinds: [chore, fix]` or `kinds: [fix]`) independently of features.
- `canon.yaml` `workflows.work_stages.<profile>.require_prior_art_receipt_schema`: validate `--prior-art-receipt <path>` on `canon works open` and `canon works describe` against a repository-relative self-contained Draft 2020-12 JSON Schema and seal `schema` and `schema_sha256` on the recorded `WorkReceipt`.
- `canon.yaml` `workflows.work_stages.<profile>.stages[].require_receipt_schema_by_actor`: enforce actor-scoped Draft 2020-12 JSON Schemas (`[{ actor, schema }]`) on `canon works hand --stage <id> --receiver <actor> --receipt <path>` and verify that the sealed receipt schema matches the claiming/taking-over actor on `claim`, `take-over`, and `check-dispatch`.
- `canon workflows close --allow-unshipped`: permit previewing and closing a legacy workflow version on changes whose governing subjects are not yet `shipped` or `adopted` (or have no adopting subject), reporting `unshippedSubjects` / `noAdoptingSubject` in the preview and requiring a person's `--approver` on `--commit` (refusing `--delegated`).

### Changed

- `canon gate check --pull-request <ref>` without `--diff`: when `canon.yaml` defines `workflows.triggers`, automatically resolve the pull-request commit range from git refs (`origin/HEAD`, `main`, `master`) against `--rev` (or `HEAD`) and evaluate file-based triggers on both linked and unlinked PRs; fail closed (`UNVERIFIABLE`, exit `1`) when the diff range cannot be determined, and fail closed when `canon.yaml` is malformed.
- `canon directives list <id>...`: when a repository registers directives and a batch mixes registered and unregistered IDs, return known directives in `data.directives` and list unregistered IDs in `data.notFound` instead of aborting the batch; single-ID `canon directives get <id>` continues to refuse unregistered IDs with `DIRECTIVE_NOT_FOUND`.
- `canon works open --prior-art-receipt <path>` and `canon works describe --prior-art-receipt <path>`: always reject empty JSON objects (`{}`) and empty-shell objects whose values are all empty strings, empty arrays/objects, or `null` with `WORK_STAGE_RECEIPT_INVALID` at `/priorArtReceipt`.

### Fixed

- `canon query --kind scenario_state` (without `--history`) and `canon search --node-kind scenario_state`: fold amended `ScenarioState` chains to the latest row per `(project_id, scenario_id)` while preserving full history under `--history`.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.83.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.83.0`.

## 0.83.0 (2027-01-01)

Add explicit directive completion verification (`needs_verification`, `done`, `standing`, `exclude-work`, `link-work`, `directives migrate-links`, non-implementing work exclusion, `~` sub-part ID canonicalization, and resilient batch directive text assembly), `canon workflows close` with pre-cutoff adoption waiver (`workflows.works_since`), append-only scenario state amendment (`canon scenarios amend`), cross-role supersede verification, cross-repo `canon works close --change <owner>/<repo>:<slug>` and `works get` config resolution, unclaimed `--brief <PATH>` work opening, and `without_code` hub roadmap enforcement.

### Added

- `canon directives mark`: add `done --evidence <TEXT> [--work <WORK_ID>]`, `standing --enforced-by <REF>`, `exclude-work --work <WORK_ID> --reason <TEXT> [--work-repo <REPO>]`, and `link-work --work <WORK_ID> [--work-repo <REPO>]`; closed implementing works move directives to `needs_verification` rather than auto-promoting to `done`.
- `canon directives migrate-links --file <PATH>`: bulk-import directive-to-work links without mutating closed works (idempotent, `--dry-run` supported).
- `canon.yaml` `directives.non_implementing`: exclude configured triage/review work kinds, performers, or deliverables from advancing directive state (shown under `beside`).
- `canon workflows close <CHANGE>... --workflow <NAME@VERSION>`: two-step preview/commit closure of unfinished workflows on already `shipped` or `adopted` changes without fabricating step `done` records or deleting ledger history.
- `canon scenarios amend <ID> --reason <TEXT> --approver <NAME>`: append-only approver correction (`corrects_digest`, `correction_reason`) for retired or superseded scenario states.
- `canon works open --no-claim --brief <PATH>`: allow opening unclaimed works with an attached brief path.
- `canon works close --change <owner>/<repo>:<slug>`: resolve linked changes across covered repositories and auto-resolve `without_code` hub repositories.

### Changed

- `canon directives register --id`: canonicalize ATIP-safe tilde part separators (`<id>~<n>`) to `<id>/<n>` so registered sub-parts roll up into their parent directive's `parts` and guard bare-parent opens (`DIRECTIVE_PART_REQUIRED`).
- `canon-server` live directive text assembly: isolate HTTP `400`/`422` batch rejections via bounded binary splitting and match both `/` and `~` part keys so one unrecognized directive id never hides verbatim text for valid siblings in the same batch.
- `canon-server` GitHub check runs: surface parsed incomplete workflow steps (`<change>: <workflow> / <step>`) and rule-level identifiers in the check-run summary without exposing private record text.
- `canon subjects move` (`→ adopted`) and `canon status`: honor `workflows.works_since` pre-cutoff waiver for historical subjects and expose `adoptedWithWaivedWorkflows` in `canon status`.
- `canon works get`: resolve stage/workflow config from the work's own repository and emit a non-fatal `CONFIG_INVALID` warning instead of aborting when another repository's workflow config cannot be validated.
- `without_code` hub repositories with `roadmap: { works: require }` and `require_present: false`: enforce `WORK_MILESTONE_REQUIRED` without requiring a local `.canon/roadmap.json` file.
- Cross-role staleness and supersede checks: verify test-target and supersede transitions across roles.

### Fixed

- `canon directives mark --dry-run`: do not emit `unchanged: true` on a dry run of a new mark.
- `canon` role skills: clarify `CANON_SESSION` environment handling.

### Rollback

- Ledger records remain append-only and backward-compatible for reads. To roll back `canon-server`, pin `0.82.1` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.82.1`.

## 0.82.1 (2026-12-31)

Add the append-only `canon directives register` registry, live read-time verbatim directive text assembly in `canon-server` (`settings.directives.textSourceUrl`), GitHub webhook `merged`/`released` directive marks, `canon docs check --changed-since`, hub roadmap work guards, and `Retry-After` handling on server reads.

## 0.82.0 (2026-12-31)

Add stage-entry and close JSON Schema receipt gates (`require_receipt_schema`, `require_close_receipt_schema`, `--receipt <PATH>`), stage-order enforcement on `canon works check-dispatch`, per-stage internal round caps (`max_rounds`) with human-answer reset, single-assignee (`workflows.single_assignee`) and unique-directive-work (`workflows.unique_directive_work`) enforcement with `canon works check-directive`, and `surface`/`activeStage` exposure on `canon works list`.

### Added

- `canon.yaml` `workflows.work_stages.<profile>`: support `require_receipt_schema` on stage rules, `require_close_receipt_schema` on stage profiles, and `max_rounds` per stage rule (`WORK_STAGE_ROUND_CONFLICT` when exceeded without an intervening human answer via `works ask` + `works settle`).
- `canon works hand --receipt <PATH>` and `canon works close --receipt <PATH>`: validate receipts against Draft 2020-12 JSON Schema, enforce `workId` cross-check and `sha256` sealing, and relay uploaded receipts automatically through `canon-server`.
- `canon.yaml` `workflows.single_assignee` and `workflows.unique_directive_work`: reject multi-actor or multi-performer `--deliver` assignments (`WORK_PERFORMER_CONFLICT`) and duplicate open works on the same directive (`WORK_DIRECTIVE_CONFLICT`).
- `canon works check-directive --directive <ID>... --receiver <ACTOR>` (`QUERY /v2/works/check-directive`): pre-dispatch directive uniqueness and conflict check, keeping `canon works check-dispatch <ID>` (`QUERY /v2/works/{id}/check-dispatch`) backward-compatible.
- `canon works list --json` (`WorkListReport` schema `1.5`): include `surface` and `activeStage` on each `WorkListed` entry.

### Changed

- `canon works check-dispatch`: enforce stage ordering (`require_order`), returning `allowed: false` with `activeStage` and `pendingStages` when the target stage skips uncompleted intermediate stages or jumps backward without a human answer.
- `canon texts`: recognize `workflows.work_stages` receipt schemas as `TextKind::Schema` and validate Draft 2020-12 JSON Schema syntax on `canon texts put`.

### Rollback

- Existing ledger records remain backward-compatible for reads. To roll back `canon-server`, pin `0.81.0` chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.81.0`. Setting `workflows.single_assignee: false` and `workflows.unique_directive_work: false` or removing `require_receipt_schema` / `require_close_receipt_schema` / `max_rounds` from `canon.yaml` disables the new guards immediately without altering stored records.

## 0.81.0 (2026-12-31)

Add generalized `workflows.work_stages` stage-owner and role-enforcement gates on `canon works` (`--surface`, `--stage-owner`, `--intake`, `--prior-art-receipt`, and `canon works check-dispatch`), add `--work-kind experiment` and `--work-kind proof`, allow independent subagent cross-reviews when both records carry distinct non-empty `session_id` values, and fix the `0.80.0` `canon board --repos` ATIP grammar regressions.

### Added

- `canon.yaml` `workflows.work_stages.<profile>` and `workflows.require_surface`: declare stage profiles (matched by `--surface` or `work_kinds`), ordered `stages` (`id`, `workflow`, `role`, `allowed_actors`, `disallow_requester`), `required_fields` (`--intake <key>=<value>`), `require_order` / `allowed_requesters`, and `require_prior_art_receipt` (`--prior-art-receipt <path>`) with no bypass switch.
- `canon works open` and `canon works describe`: accept `--surface <NAME>`, repeatable `--stage-owner <stage>=<actor>`, repeatable `--intake <key>=<value>`, and `--prior-art-receipt <PATH>`; enforce required work kinds (under `workflows.required: true`), surface declaration (including `--work-kind fix`), required stage owners, and fail-closed stage role checks (`WORK_STAGE_REQUIRED`, `WORK_STAGE_ROLE_DENIED` / `WORK_STAGE_ROLE_MISMATCH`, `WORK_STAGE_INPUT_REQUIRED`).
- `canon works check-dispatch <ID> --receiver <NAME> [--stage <TEXT>]` and `workflowPlan` on `canon works get --json`: expose the active stage, assigned owner, required role, and dispatch verdict for external dispatch guards (supported in both local CLI and `canon-server` read path).
- `canon works claim`, `canon works hand --stage <TEXT>`, and `canon works take-over`: enforce active-stage role rules and sequential stage handoff order.
- `--work-kind experiment` (`WorkKind::Experiment`) and `--work-kind proof` (`WorkKind::Proof`).

### Changed

- Independent review attribution (`canon-gate` and `canon-cli` `authors`): when both records carry distinct non-empty `session_id` values, two sessions sharing the same `actor` are treated as independent for cross-review; empty or missing `session_id` falls back to actor comparison.
- `canon board --repos`: accept repeatable `--repos <REPO>` (removing comma-splitting `value_delimiter`) to conform to ATIP option grammar.

### Fixed

- Restore ATIP catalog and typed serialization tests on `main` (`REPO` placeholder registration, `PortfolioObject` opaque schema registration, and `board --repos` repeatable option grammar).

### Rollback

- Existing ledger records remain backward-compatible for reads. To roll back `canon-server`, pin the previous Helm chart version and image digest in deployment manifests; to roll back the CLI, install `@monotide/canon@0.79.2` (the last published release; `0.80.0` was not published to npm). Removing `workflows.work_stages` and `workflows.require_surface` from `canon.yaml` disables stage enforcement immediately without altering stored records.

## 0.80.0 (2026-12-31)

Mark unlinked milestones (`Counted::Nothing`) as `unknown` instead of `planned` (and expose `milestonesUnknown` on `BoardSummary` and portfolio summaries), and add `canon board --repos <REPO,...>` for multi-repository portfolio aggregation in both local and remote modes.

### Added

- `canon board --repos <REPO,...>`: aggregate a multi-repository `PortfolioBoardReport` across comma-separated or repeatable repositories (local paths in local mode, or `<owner>/<name>` names against a canon server via `--server`, `CANON_SERVER`, or `canon.yaml` `remote.url` without requiring `--repository`), forwarding `--since` and `--directives`, supporting `--fields`, and counting inaccessible/missing remote repositories in `omittedRepos`.
- `BoardSummary.milestonesUnknown` and `PortfolioSummary.milestonesUnknown` (CLI and `canon-server` `/web/api/board`): report the number of milestones in the `unknown` state.

### Changed

- `canon milestones` and `canon board`: evaluate milestones with no linked items, subjects, changes, works, chains, or release (`Counted::Nothing`) as `unknown` instead of `planned`, so unlinked milestones are never presented as scheduled/ready work.

## 0.79.2 (2026-12-31)

Expose milestone `target`, `owner`, and CPM `rootBlockers` on `canon milestones list` and `canon milestones get`, and extend `prose.code-citation` on draft briefs to check `## Materials` and the brief header (`#` title and `Source:` line) while keeping line-number-free design/research references and governance IDs valid.

### Added

- `canon milestones list` and `canon milestones get`: include `target` (preferring the latest `milestone_event` ledger target over `spec/roadmap.json`), `owner`, and transitive CPM `rootBlockers` on `MilestoneLine` (both `--json` and human output), evaluating the full roadmap graph in `get` so `rootBlockers` matches `list` and `board`.

### Changed

- `prose.code-citation`: check `## Materials` and the brief header (`#` title and `Source:` line, skipping only canon's `Approved:` line) on unapproved drafts; block code files, function calls, line numbers (`:42`, `#L10`, `#l10`, `984행`, `10-20줄`, `line 42`, `L42`), and table/code identifiers while allowing line-number-free design/research document references (`.md`/`.mdx`/`.rst`/`.adoc`/`.txt` with `#section` or `@sha#anchor`) and repository issue/PR refs in `Source:` and `## Materials`, as well as governance IDs (`dir_…`, `hof_…`, `chn_…`, `GT-…`, `DOC-…`, `MEM-…`) across draft briefs. Already-approved and `shipped` briefs remain exempt.

## 0.79.1 (2026-12-31)

Fix workflow enforcement and `min_versions` / retirement edge cases (`#528`) so `subjects move --to adopted` validates attached workflows without leaving in-flight changes stuck behind `WORKFLOW_RETIRE_CONFLICT`.

### Fixed

- `canon subjects move --to adopted`: check attached workflow completion on governing changes while keeping the legacy zero-workflow exemption; refuse adoption when the original or only attached workflow has unfinished steps (even with `--override-reason`), allow `--override-reason` to waive unfinished steps of a later-attached workflow version when an earlier version of the same workflow completed all selected steps (recording waived steps structurally in `Subject.status_override.waived`), keep `MalformedEvidence` violations such as `WORKFLOW_STEP_NOT_SKIPPABLE` blocking, and report `ran surface-review` and `ran open-blocker` accurately in guard stderr output.
- `canon workflows` (`min_versions`): recognize in-flight changes that already started an older workflow version via tagged records or an approved brief's `workflow:` frontmatter tag (`approved_workflow_tag`), while refusing unapproved brief edits that lower `workflow:` below `min_versions`.
- `canon workflows retire --successor`: allow retiring a workflow version requested via a brief's frontmatter `workflow:` tag (while keeping scale-level and trigger requirements enforced and all uncompleted successor steps pending).

## 0.79.0 (2026-12-31)

Add execution-receipt sealing (`--run-verify` with RFC 8785 JCS `receipt_sha256` tamper detection), structural code-diff hygiene telemetry (`diffHygiene`), non-convergence escalation closing (`--non-convergence`, `--attempts`, `--escalated-to`), external `decision:<ref>` verification (`#527`), structural `--work-kind fix` bypass guard, daily opened/closed counts and workflow skip summaries on `works report`, `board`, and `canon-server` portfolio APIs, a read-only Vault research endpoint and `/web/board` dashboard pages, and `[from --outcome] ` fallback reporting.

### Added

- Execution-receipt runner and tamper detection (`GAP-6`): `canon works close --run-verify <CMD>` and `canon works verify --run-verify <CMD>` execute a verification command locally, capture exit code and bounded output, seal `receipt_sha256` via RFC 8785 JCS over `{command, exit_code, output_excerpt, basis_rev, issuer_session}`, and surface tampered seals as `receipt_tampered` in `canon works report` (refused with `REMOTE_OPERATION_UNSUPPORTED` on `canon-server`).
- Structural code-diff hygiene telemetry (`GAP-7`): `canon works close` computes `diff_hygiene` (`added_suppressions`, `outside_scope_files`, `dangling_deleted_refs`, `suppression_lines`) strictly from git diff metrics and surfaces `hygiene_suppressions` in `canon works report`.
- Non-convergence escalation (`GAP-8`): `canon works close --non-convergence <GATE> --attempts <N> --escalated-to <TARGET>` closes unresolvable verification failures honestly and flags `non_convergence` in `canon works report`.
- External `decision:<ref>` existence verification (`#527`): `works.decision_verifier` in `canon.yaml` or `CANON_DECISION_VERIFIER` (`http(s)://`, `file:<path>`, or local command) verifies `decision:<ref>` deliverables fail-closed with `WORK_RESULT_INVALID`.
- Daily opened/closed split (`daily`) and workflow skip attribution (`workflowSkips` with `actor` and `rationale`) on `canon works report`, `canon board`, and `canon-server` `/web/api/board`.
- `[from --outcome] ` fallback distinction (`fromOutcome`, `outcomeFallback` vs `explicitWhatChanged`, `outcome_fallback` flag) on `canon works report`.
- Read-only Vault research proxy (`GET /web/api/vault/research`) configured via `vault: { indexUrl, timeoutMs }` in `canon-server` (zero local DB persistence) and dashboard `/web/board` + `/web/{owner}/{name}/board` views.
- Pre-release `forca` CLI compatibility check script (`scripts/check-forca-compat.sh` and `just forca-compat`).

### Changed

- Structural `fix`-vs-new-feature closing guard: under `workflows.required: true`, `canon works close` refuses `--work-kind fix` works without a started workflow when git diff metrics add 3+ new non-test source files and >=200 lines (`WORKFLOW_REQUIRED`), without prose word blocklists.
- `canon works settle-released --release-version`: enforce strict `semver::Version::parse` instead of loose dot-separated parsing.

### Fixed

- `canon texts put`: allow uploading unlocked workflow definitions one by one when a referenced `handsTo` target workflow is not yet saved, emitting a warning until `canon workflows lock`.
- `canon-cli` internal cleanups: cache `workflows.works_since` lookup per repository in `tags.rs` and avoid redundant `place.settle()` calls in `settle_released.rs`.

## 0.78.0 (2026-12-31)

Add formal verification evidence and model-digest staleness gates (GT-1507), operator-verifiable closing narratives with `canon works verify` / `canon works report` / `canon works wait --wait-kind release` / `canon works settle-released`, review reproduction proof fields on findings and reviews (`P2`), and `workflows.works_since` grandfathering for legacy unapproved briefs.

### Added

- Formal verification evidence (`EvidenceRecord.check`, GT-1507): `canon evidence add --check-kind <test|simulation|model-check|proof>` with `--check-tool`, `--model-path`, `--check-property`, `--check-theorem`, `--check-seed`, `--check-samples`, `--check-max-steps`, `--check-bound`, `--check-axiom`, `--check-assumption`, and `--check-replay-ref`.
- Formal model-digest staleness and change tracking (`canon-gate::formal_check`): bind `--model-path` bytes into `check.model_digest` so model edits or deletions trigger `stale-evidence` (`model_changed` / `model_missing`), and surface removed properties (`removed_properties`) and newly added assumptions/axioms (`added_assumptions`) across revisions.
- Operator-verifiable closing reports on `canon works close`: `--what-changed`, `--verified-at`, `--observation-surface <user-live|deploy-shape|repo-test|internal-metric>`, `--basis-rev`, `--verify-command`, `--verify-exit-code`, `--verify-output`, `--requested`, `--unmet`, `--no-change-reason`, and `--closing-report <PATH>`, plus `canon works verify <ID> --verdict <confirmed|refined|downgraded|evicted> --note <TEXT>` and `canon works report [--since <TIMESTAMP>] [--until <TIMESTAMP>] [--directive <N>]`.
- Structured release waits and settlement: `canon works wait <ID> --wait-kind <due|work|release|window|person|deploy-window|other> --ref <TEXT>` and `canon works settle-released --release-repo <owner/name> --release-version <semver>`.
- Review reproduction proof fields (`P2`): `canon findings create --repro-cmd <TEXT> --observed <TEXT> --expected-outcome <TEXT>` (carried over byte-identically on `findings close` and exposed in `findings list --json`), plus `canon reviews {scenario,change,brief,surface} --dropped-count <N> --clean-pass`.

### Fixed

- `canon briefs check` / `canon changes list`: honor `workflows.works_since` for unapproved legacy briefs created before the cutoff so enabling `workflows.required: true` or raising `workflows.min_versions` does not mark older unapproved briefs `unreadable`, while preserving existing approvals without re-approval.
- `canon works close`: fail loudly when reading malformed `WorkflowEvent` JSON instead of silently skipping it, and emit the `WORKFLOW_REQUIRED` warning on idempotent replay when the stored closing recorded `workflow_unstarted: true`.

## 0.77.1 (2026-12-31)

Enforce started workflows on qualifying `canon works close` calls, require explicit `--work-kind` on `canon works open` and `canon works describe` when `workflows.required: true`, add a `workflows.works_since` rollout cutoff, and add `workflows.min_versions` to require newer workflow versions for newly started work while letting already-started work finish on its existing version.

### Added

- `canon works close --change <CHANGE_ID>`: explicitly names the change whose started workflow covers a closing work (in addition to automatic resolution from `change:` / `changes#` targets, `evidence:` records, and linked pull requests, commits, or branches).
- `canon.yaml` `workflows.works_since` (optional RFC 3339 timestamp): hard-blocks qualifying works opened at or after `works_since` without a started workflow (`WORKFLOW_REQUIRED`), while allowing older pre-cutoff works to close with `workflow_unstarted: true` recorded on the `WorkClosing` ledger event and a `WORKFLOW_REQUIRED` warning in `meta.warnings`.
- `canon.yaml` `workflows.min_versions` (optional `<workflow-id>: <semver>` map): refuses starting a workflow version below the configured floor on any change that has no prior non-retire event under that version (`WORKFLOW_RETIRE_CONFLICT`, `reason: "WORKFLOW_RETIRED"`), while allowing changes that already started on an older version to finish on it.

### Changed

- `canon works open` and `canon works describe`: under `workflows.required: true`, refuse omitted `--work-kind` (`exit 2`, `WORKFLOW_REQUIRED`) so callers cannot silently default to `fix` and bypass the workflow gate.
- `canon works close`: under `workflows.required: true`, refuse closing `build` works and `documentation` works targeting `design#` when no linked change has a started workflow (`judge`, `done`, or active trigger `waive`; `WORKFLOW_REQUIRED`), and refuse when a linked change carries a standing `skip` on a `skippable: false` step (`WORKFLOW_STEP_CONFLICT`, `reason: "WORKFLOW_STEP_NOT_SKIPPABLE"`). `fix`, `research`, `survey`, and non-design `documentation` works remain exempt.

## 0.77.0 (2026-12-30)

Add exception subject statuses (`adopted`, `hotfixed`) with surface-level reviews and post-incident review tracking, structural design-document linting (`canon docs check`), directive-part and closing-reference guards, and remove prose word-list scanning from brief checks.

### Added

- Exception subject statuses (`adopted` and `hotfixed`): `canon subjects move <id> --to adopted --reason <text>` (requires a current passing surface review and zero open blockers) and `canon subjects move <id> --to hotfixed --reason <text> [--pir-days N] [--change <id>]` (enforces `hotfix.max_pir_days` up to 7 days, blocks overdue subjects via subject-scoped `hotfix-pir-overdue`, and restores `prior_status` after post-hotfix evidence and review).
- `canon reviews surface <NAME> --subjects <ID>... --verdict <pass|reject> --fidelity <shown|partly|not-shown>`: records surface-level reviews with `--except <subject>=<verdict>`, `--code-scope <GLOB>`, and meaning-based staleness (`surface-review-stale`) keyed on scenario/brief digests and `code_scopes` rather than commit distance.
- Honest `SubjectReport.steps` (`StepState`: `done` / `current` / `todo` / `skipped`) and `MilestoneProgress.unverified`, keeping `adopted` and `hotfixed` subjects distinct from `shipped` across `canon status`, `canon subjects get`, `canon roadmap check`, and `canon board`.
- `canon docs check <PATH>... [--section-only] [--supersedes <JSON>]`: structural design-document linter covering `design-doc/*` rules (`frontmatter-required`, `chapter-structure`, `required-scenes`, `decision-grounded`, `superseded-ground`, `tech-constraint-dated`, `no-status-prose`, `no-untracked-tbr`, `no-product-code-leak`) without prose word-list scanning.
- Directive and closing-reference guards: `canon works close` verifies `evidence:` and `decision:` deliverable references against actual ledger records and structured references; `canon directives list` / `get` surface unrecorded numbered sub-part gaps; `canon works open` validates directive number syntax and rejects bare parent directives (`DIRECTIVE_PART_REQUIRED`) when numbered sub-parts already exist.

### Changed

- Brief linting removes prose word-list scanning (`brief.deletion-word`, `brief.contact-word`, and `ReviewBriefReport.asked`) in favor of structural frontmatter `kind` and `touches` checks (`brief.no-kind`, `brief.touches-missing`).

### Fixed

- `canon-server`: classifies `works.align` under `Others::Awaited` so aligned works project cleanly on remote boards, and stabilizes `works_milestone_17` timing.

## 0.76.3 (2026-12-30)

Expose closing attribution and deliverables directly on `canon board` work rows so callers can read who received or closed a work and what it delivered in a single snapshot query.

### Added

- `canon board`: adds `work.closedBy` (actor of the closing event; omitted for open, withdrawn, or imported-closed works), `work.receiver` (latest hand-over target or imported receiver), and `work.results` (all recorded results from closing and imported-end events) to each `BoardWork` entry.

## 0.76.2 (2026-12-30)

Add `canon works align` for post-open milestone/off-roadmap alignment, resolve cross-repository `for_repositories` roadmaps in membership and `roadmap.works: require` checks, and separate off-roadmap works from unlinked works on `canon board`.

### Added

- `canon works align <id> (--milestone <id>... | --off-roadmap <reason>)`: records a `WorkContent::Align` event on any open work (including undescribed imported works and works held by another actor) to bind direct milestones or record an off-roadmap reason without state or hold conflicts.
- `canon board`: exposes `work.offRoadmap`, `summary.offRoadmapWorks`, and top-level `offRoadmapWorks`, keeping explicitly off-roadmap open works separate from `unlinkedWorks`.
- `scripts/check-release-workflow-safety.py`: enforces `deploy/chart/canon-remote/Chart.yaml` `version` and `appVersion` parity with `Cargo.toml`.

### Fixed

- `Roadmaps::of` and `Roadmaps::judge_with_direct` now include `for_repositories` when resolving milestone membership (`links.chains`, `links.works`, `links.items`, and bare `--milestone <id>` references), so cross-repository works recorded in a hub repository match their target repository's roadmap.
- `Roadmaps::requiring` now checks `for_repositories` alongside `targets`, enforcing `WORK_MILESTONE_REQUIRED` when opening a cross-repository work for a repository with `roadmap.works: require` even when item targets carry no repository prefix.

## 0.76.1 (2026-12-30)

Project the latest `milestone_event` ledger target dates directly onto `canon board` (including remote repositories without merging roadmap file edits) and separate pulled-in target moves from slips.

### Fixed

- `canon board` and `canon-server` portfolio/product board endpoints now project the latest `milestone_event` target date (`target_set`, `target_slipped`, `target_pulled_in`) over the roadmap document's `target` field, keeping `target`, `late`, `summary.milestonesLate`, `onTime`, and critical-path metrics immediately in sync with the ledger on remote repositories.
- `canon milestones reschedule` now resolves the prior target date from the latest `milestone_event` ledger entry before falling back to the roadmap document, and records earlier moves (`to < from`) as `target_pulled_in` instead of `target_slipped`.
- `canon board --since` now reports pulled-in milestones (including earlier `target_slipped` records with `to < from`) under `delta.pulledInMilestones` and excludes them from `rescheduleCount` and `delta.slippedMilestones`.
- `canon roadmap check` with `roadmap.require_target: true` now accepts targets recorded in the `milestone_event` ledger in addition to the roadmap document.

## 0.76.0 (2026-12-30)

Direct work-to-milestone binding, schedule-change ledger, unified DAG checks, empirical duration calibration, and portfolio board (`canon-0-76-roadmap-tracking`).

### Added

- `canon milestones reschedule` and `canon milestones health`: record append-only `milestone_event` records (schema 1) for target-date changes (`target_set`, `target_slipped`) and declared health (`health_declared`), updating the roadmap target date and reporting `retroactiveTarget` and `onTime` without rewriting prior targets.
- `canon works open --milestone` / `canon works describe --milestone`, `--for-repository`, `--ready`, and `canon works close` estimation/actuals telemetry (`--estimate-raw-min`, `--actual-active-min`, `--actual-wait-min`, `--machine-wait-min`, `--blocked-wait-min`, `--actual-subagent-min`, `--wait-split-status`, `--tokens-in`, `--tokens-total`, `--attribution-method`, `--variance-reason`).
- `canon works calibrate`: empirical Bayes shrinkage from the `0.10` prior toward direct measured estimate-to-actual pairs (from closed works or `--actuals-tsv`), isolating prorated rows and reporting sparse classes explicitly without monetary cost fields.
- `canon board --since <TIMESTAMP>`: period deltas, scope-separated burn-up counts, stale open asks (`roadmap.stale_ask_hours`), critical-path float, computed risk, transitive root blockers, and a three-line hot-sheet summary.
- `canon graph audit`: checks forward gaps, backward orphans, and dependency cycles across directives, items, milestones, workflows, and works.
- `canon-server`: read-only portfolio board endpoint (`GET /web/api/board`), mirrored release-tag resolution for release milestones, and `milestones.reschedule` / `milestones.health` support.
- `canon works block` validation and automatic settling of standing blocks with newly ready work reporting on `canon works close`; cross-repository `dependsOn`, cycle detection, and `roadmap.require_owner` / `roadmap.require_target` checks in `canon roadmap check`; unexplained target-date edit check in `canon gate check --diff`.

## 0.75.0 (2026-12-29)

Single-snapshot product board and default `.canon/roadmap.json` discovery (`canon-0-75-board`).

### Added

- `canon board`: returns works, milestones, subjects, directives, blockers, unlinked works, timeline, unread sources, and optional roadmap/status passthrough sections (`stages`, `layers`, `rows`, `questionsWaiting`) from one repository snapshot.
- Default `.canon/roadmap.json` path fallback when `roadmap:` is omitted from `canon.yaml`, plus `GET /repos/{owner}/{repo}/v2/board` on `canon-server`.

## 0.74.0 (2026-12-29)

Evidence staleness can now be judged from the latest default-branch CI run instead of commit distance (`canon-0-74-ci-run-staleness`).

### Added

- `canon ci-runs add --report junit:<path> [--report ...] --from-ci`: combines one or more JUnit shard reports from a default-branch CI run into a single `ci_run` record (schema 1) and rotates older runs past `keep` (default 5) into `.canon/archive/kind=ci_run`. Refuses pull-request events (`CI_RUN_PR_CONFLICT`), unknown commits (`COMMIT_REQUIRED`), malformed JUnit (`EVIDENCE_BINDING_INVALID`), and missing reports (`INPUT_INVALID`).
- Lint rule `ci-run-stale` (`level: off | hint | info | warn | error`, default `warn`; `max_run_age_days`, default 7): when active, passing bound tests in the latest default-branch `ci_run` keep scenario evidence fresh past `max_commits_behind` across `canon gate check`, `canon status`, and `canon-server`. Failed, skipped, or omitted bound tests are reported stale by test case name; an absent `ci_run` emits one non-blocking `ci_run_missing` advisory; an aged run after code changes emits one `ci_run_stale` finding. Non-test evidence without `surface_ref` emits a non-blocking `no_test_case` advisory and becomes stale only when a declared `surface_ref` path changes.
- `canon-server`: accepts `canon ci-runs add --from-ci` from GitHub Actions OIDC callers on the default branch and verifies the commit on the repository host.

### Changed

- Building canon from source now requires Rust 1.101.0 (#292).

## 0.73.0 (2026-12-30)

Every lint rule has a level, `off`, `hint`, `info`, `warn` or `error`, in one section of the policy (`canon-0-72-lint`).

A server answers `works get` without a new canon while nothing the answer stands on has moved, `works list` says which works to read again, and an import asks for the commits its records name many at a time (`canon-0-73-server-load`, #476, #488).

A workflow trigger asks the linked changes whose `touches` names the files that raised it, not every one (`canon-0-73-trigger-paths`, #484).

### Before you upgrade

- **Upgrade canon on every machine, in CI and on the server first. Then move the policy.** An older canon fails `canon gate check` on the key `lint`.
- `canon migrate` moves `reviews`, `staleness`, `test_targets`, `spec_coverage` and `experimental.evidence_binding` into `lint`. It shows each rule before and after and writes nothing. A person then runs `canon migrate --commit --plan-digest <digest> --approver <name>`, which writes the policy and its approval together. The lines of an old key go with the comments among them, every other byte of the file stays, and `lint` is written with the comments `canon init` puts there. A brief it leaves in the old format does not hold the move up. An `Approved:` line beside the records of its change approves nothing: the run names a newer one and goes on, where it was refused with `APPROVAL_STATE_CHANGED`. An agent that records a person's answer adds `--note`, `--relayed-via`, `--relay-ref` and `--actor`, as for `canon policy approve`.
- The moved policy asks for the same as before, and what was a violation stays one. One case changes, and the preview says so: with `spec_coverage.scope` and nothing but `require_proof: { mode: warn }`, a scenario that names a subject without a record becomes a warning.
- Whoever runs a canon server moves the policy of each repository with `canon-server migrate --repository <owner/name> --approver <name> --note "<their words>" --relayed-via <tool> --relay-ref <source>`; the approval says that their answer was passed on. Without `--approver` the command, like `canon-server import`, finishes everything else and warns with `POLICY_MIGRATION_WAITS`.
- `canon migrate-revert` does not take back a policy that a person approved. Restore `.canon/policy.yaml` and `.canon/policy.approval.json` from git.
- What the server keeps of `works get` asks for nothing to be moved, in either direction: it is in the server's memory and ends with it, and no record, setting or table of the database changes for it. On 0.72 again, a client that compares `version` reads by `movedAt`, since 0.72 does not send it.
- **A check of a pull request with several changes can ask fewer of them.** Where every file that raised a trigger is in the `touches` of a change that may leave others out, a change that names none of them is not asked, and its waivers and steps do not answer that trigger. Such a change still owes the trigger's workflow, or answered after each of those files was first changed in the range, its answer being as old as the required workflow completed longest ago; an older waiver or finished step leaves nobody out, and neither does a change whose subjects are all shipped or a shallow clone that cannot date the files. Where no brief lists a path, the same changes are asked as before.

### Added

- `lint` in `.canon/policy.yaml`: `lint.rules` gives a rule a level and its options, and `lint.exclude_lanes` names the scenario lanes left out. The rules are listed in `canon skills get canon-policy`.
- A rule judges the records written after a person approved it. One you turn on or tighten leaves the earlier records alone.
- Only what a person approved changes what is asked. After an edit nobody approved, writes and moves go by the rules approved last. A policy nobody approved asks no rule for less than its default.
- `canon policy get` lists every rule with its level, its options and since when it holds. `canon context` shows the same under `policy.lint`.
- `brief.set-aside` (`warn`): `canon briefs check` tells of a line that writes down a discarded option (`Rejected:`, 「버린 안:」, 「却下案:」) and names no decision, or nothing but the decision. A decision is named by a match of `workflows.patterns` in `canon.yaml`; a repository that declares none is not asked. Briefs approved before 2026-12-30 are left alone (`canon-0-73-set-aside`, #486).
- `version` in each row of `canon works list --json`. It is another one once `canon works get` shows you something else of that work, so whoever follows many works reads only those whose value moved. Unlike `movedAt` it moves with a saved draft, a claim, a take-over and a release, and when another work or an item changes the answer. The last call of a holder, `holder.seen`, does not move it (#476).
- `draftAt` in the same row: when the last draft of the work was saved, as `canon works get` shows it. Whoever asks only for that no longer reads every work (#476).
- `canon gate check --diff` says who a trigger was asked of where it left a change out or a change's answer was older than its files or could not be dated, in text and as `data.triggerClaims` (`trigger`, `asked`, `notAsked`, `answeredBefore`, `undated`); the summary of the check on GitHub names them too.

### Changed

- A policy with a key written twice is wrong, wherever the key is: `canon gate check` and the writes say so, and `canon policy approve` refuses it.
- Removing `.canon/policy.yaml` beside `.canon/policy.approval.json` fails closed, as an edit of the policy does.
- An approval of the policy records its time with the fraction of a second. A time of its history more than a day ahead of now makes the approval unreadable.
- `canon init` writes the levels `light`, `standard` and `strict` as `lint` rules. Until a person approves that policy, its rules judge no record.
- The text of `canon context` names the lint rules the policy sets instead of `staleness`, `spec_coverage`, `experimental.evidence_binding` and `reviews`.
- `canon migrate` takes `--approver` and `--note` without `--relayed-via`.
- The violations of `ci-run` and `proof-level` begin with the name of the rule instead of `spec_coverage.require_ci_run` and `spec_coverage.require_proof`.
- `canon status --json` is `statusVersion` 6: `policy.lint` lists the rules the policy writes, in place of `policy.spec_coverage`. The text shows a line for each rule.
- `canon context --json` is `capabilityVersion` 7: `policy.lint` replaces `policy.staleness`, `policy.spec_coverage`, `policy.evidence_binding` and `policy.reviews`.
- A canon server keeps the answers of `works get`, at most 64 MiB of them, and gives one again byte for byte until its work, another work on the same items, an item, a roadmap it asked, the settings or the code moved, or the day in UTC ended. The last call of the holder is always the present one. What a token may not read, no kept answer tells it (#476).
- `canon-server import` asks for the commits that records name in fetches of up to 256 instead of one by one. A commit the code host lacks is left out, and the others are still asked for together. `missingCommits` says the same as before (#488).
- A trigger raised by a range is asked of the changes whose brief's `touches` names one of its files. A file that no change which may leave others out names is asked of every change, as before. A change whose brief does not read, one that started the workflow and one whose own `touches` holds it to the trigger are still asked. An unmet trigger names `touches:` as the way to say whose files they are (#484).

### Removed

- The policy keys `reviews`, `staleness`, `test_targets`, `spec_coverage` and `experimental`. canon reads neither them nor a `lint` section beside them: `canon gate check` fails with one violation that names the keys and `canon migrate`, grades no rule until they are gone, and a write that a rule judges is refused with `CONFIG_INVALID`.

### Fixed

- `canon-server import` gets a new credential for each call of the code host. An import that took longer than an hour ended when the token of the GitHub App did (#488).

## 0.72.0 (2026-12-29)

A pull request that raises a workflow trigger and links no open change no longer passes (`canon-0-72-unlinked-pull-request`, #480).

A repository on a server takes a new workflow together with the evidence schemas it names, and `canon workflows check` warns of a verified step that anyone may skip (`canon-0-72-workflow-files`, #482, #479).

### Before you upgrade

- **A green check of an open pull request can turn red in a repository whose `canon.yaml` has `workflows.triggers`.** Link the pull request to an open change (`canon changes link <change> --url <URL>`) and record the steps the trigger asks for. A repository without triggers gets the same checks as before, to the letter.
- On a server a waiver recorded with `--one-pr` answers no trigger, because the server does not see which records a pull request brings. Record it without `--one-pr`.
- Going back to 0.71.0 or 0.70.0 needs no migration: no record or setting changes. A schema saved with `canon texts put` stays where it is and is read as before.

### Added

- `canon texts get`, `list` and `put` take the evidence schemas that the workflow definitions name below `.canon/schemas/`. Save the definition first: it is saved with the warning `WORKFLOW_SCHEMA_REQUIRED` while a schema is missing. `put` does not change the bytes of a schema that a locked version names, and it saves no schema outside `.canon/`, which is committed with the code (#482).
- `canon workflows check` warns (`WORKFLOW_SKIP_UNCHECKED`) of a step with an independent `verify` that is `skippable: true`, because a skip with any rationale settles it. No exit status or lock state changes (#479).

### Changed

- `canon gate check --pull-request <n> --diff <base>...<head>` is `fail` when the range raises a trigger and the pull request links no open change. Each trigger is one violation with some of the files that raised it and the command that links a change. It was `none`, which passes. Without a trigger in the range it is still `none`, and without `--diff` nothing changes (#480).
- The check that `canon-server` puts on a pull request judges the triggers over what the pull request adds to its base, by the branches of that moment. When it cannot fetch the base it is `action_required` and asks again. Another base is judged again (#480).

### Fixed

- A pull request that links only closed changes, while its files record steps of an open one, is held to the steps of the open change. The gate asked for them and left them out of the answer (#480).
- The storage guide told every session to set `CANON_SESSION`. Inside a harness that has a session of its own another value is refused, so the guide says to leave it unset there.

## 0.71.0 (2026-12-29)

The check of a pull request reads the records of its own changes and little else (`canon-0-71-pull-request-reads`, #374).

A new scenario no longer takes the evidence of a removed one that had its number, and a batch of retirements is written whole or not at all (`canon-0-71-scenario-ids`, #467, #468).

The two options of `canon findings settle` that name what is missing have names of their own (`canon-0-71-missing-source-options`, #445).

### Before you upgrade

- A script that calls `canon findings settle --change` or `--review` writes `--missing-change` or `--missing-review` instead. In `--input` the keys are `missingChange` and `missingReview`. The refusal of an old name says the new one.
- The answer of `canon gate check --pull-request` counts evidence grades, coverage and concurrent events only over what it judges. A reader that took them for the figures of the repository reads `canon gate check`.
- A pull request that brings in an archived record which does not read is now blocked, whichever change the record belongs to, when the check gets the range (`--diff`). Before, the reasons named the file and the check passed.
- `canon scenarios create` refuses a number that records name. A tool that numbers scenarios itself takes the number the hint gives.
- Going back to 0.70.0 needs no migration: no record or setting changes. An index in `.canon/index/` is made again.

### Removed spellings (0.71)

<!-- canon:generated removed-071 begin -->
| 0.70.0 spelling | 0.71.0 spelling | What changed |
|---|---|---|
| `--change` on `canon findings settle` | `--missing-change` | it names a change whose record is gone |
| `--review` on `canon findings settle` | `--missing-review` | it names a review whose record is gone |
<!-- canon:generated removed-071 end -->

### Changed

- `canon gate check --pull-request` opens the records its changes turn on, in the ledger and in the archive. In canon's own repository its peak memory is 145 to 156 MB instead of 438 MB, also on a first call that has no index yet, and with `--release` 191 to 219 MB instead of 850 MB. Verdicts, violations, reasons and exit codes stay as they are, but for the archived records above. A broken archived record of another change that the range does not touch shows in `canon gate check` alone (#374).
- `canon scenarios retire` and `canon scenarios supersede` check every element of a batch before they write. The required case is asked of what the batch leaves on a surface, so the order of the elements no longer matters, and when one is refused none is written. In a repository whose records are on a server the elements are still sent one by one, and a batch that mixes folders and servers is refused before anything is written (#468, #473).

### Fixed

- `canon scenarios create` refuses a number that evidence, reviews, audits or divergences name while no `.feature` file declares it (`SCENARIO_CONFLICT`, reason `NUMBER_HAS_RECORDS`). The hint names the next number of the surface that is free, and says that bringing the removed part of the file back from git brings its evidence back too (#467).
- `canon migrate` moves the records of a repository where an approval stands in a record with its digest and the brief has no `Approved:` line. It stopped with `MIGRATION_INVALID` (`APPROVAL_STATE_CHANGED`) and rolled back, because the state it read before the step overlooked that approval.

## 0.70.0 (2026-12-28)

canon names the files that made each piece of evidence stale (`canon-0-70-stale-paths`, #130).

A waiver of a workflow trigger can say which of the trigger's reasons it stands on, and one recorded by mistake can be withdrawn (`canon-0-70-waiver-reason`, #422).

`status`, `gate check` and the writes read each record and each code tree once per call (#374).

A checkout whose records moved to a server works again, whatever an old canon left in its `.canon` (`canon-0-70-moved-checkout`, #463).

The rest of the identifiers people read are short (`canon-0-70-short-ids`, #427).

### Before you upgrade

- **Upgrade every checkout, CI job and server that reads the repository before you write `waive_reasons` into `canon.yaml` or run `canon workflows unwaive`.** An older canon still counts a withdrawn waiver, and refuses a `canon.yaml` whose keys it does not know.
- A committed `.canon/REPORT.md` differs once, because its identifiers are shorter: run `canon report build` and commit it.
- Going back to 0.69.0 needs no migration. Take `waive_reasons` out of `canon.yaml` first; withdrawn waivers count again.

### Added

- `staleEvidence` in the answers of `canon status` (for each subject) and `canon gate check`: the scenarios whose evidence is stale because code moved, with the cause and the changed paths. The text shows the first three paths and how many more there are. What cannot be known reads `changed paths unknown`. Violations and exit codes stay as they are (#130).
- `waive_reasons` on an entry of `workflows.triggers` in `canon.yaml`. `canon workflows waive` then asks for one of them as `--waive-reason`, and `canon workflows status` and `canon gate check --diff` show it. An older waiver of such a trigger reads `reason not named` and still counts (#422).
- `canon workflows unwaive <change> --trigger <id> --rationale <why>` withdraws the waivers of a trigger. Their records are kept, and `canon workflows status` shows who withdrew them (#422).

### Changed

- A write, `canon status` and `canon gate check` read each record and each code tree once per call. In canon's own repository `canon evidence add` takes 0.54 s instead of 1.23 s, `canon reviews scenario` 0.83 s instead of 1.33 s, and `canon gate check --pull-request` 2.4 s and 395 MB instead of 3.1 s and 521 MB. The answers stay the same (#374).
- The Review Rounds panel, the snapshot banner and the delegated approvals of the dashboard, the Inputs and Review rounds tables of the report, and the text of `canon trace` show eight digits, more only where two shown together begin alike. `--json`, records and snapshots keep the full values (#427).
- The message of a launcher that has no binary for its platform says how to repair the install. For `bunx` and `npx` it names the folder to remove, since they use the broken install again (#464).

### Fixed

- `canon init`, `canon init-check`, `canon skills-install` and `canon skills-check` no longer stop with `MIGRATION_REQUIRED` over records that an old checkout left in `.canon` when `canon.yaml` points to a server. The files are neither read nor deleted (#463).
- A release publishes `@monotide/canon` only after npm shows its four platform packages, so an install right after a release gets its binary (#464).

## 0.69.0 (2026-12-28)

An open work that is already done says so, and what was looked for before a work can be recorded after it was opened (`canon-0-69-leftover-works`, #452, #458).

A record says how the session it names was known (`canon-0-69-session-origin`, #379, #454).

A brief whose `Source:` line is a sentence is a change like any other (`canon-0-69-brief-reading`, #451, #434).

canon records that one change replaced another, without closing it in a person's name (`canon-0-69-replaced-change`, #450).

On a canon server a task of a plan document takes evidence (`canon-0-69-plan-tasks-on-server`, #444), and old evidence that could not be sent is sent soon after instead of a day later (`canon-0-69-archive-retry`, #460).

`canon changes list` right after a write is about ten times as fast on a large ledger (#374).

### Before you upgrade

- **A script that reads the warning `BRIEF_APPROVAL_STALE` reads `BRIEF_APPROVAL_CARRIED` instead** (#450). The old code is now only the refusal of an approval that no longer holds. Records written past such an edit name the new code in `approval_carried`; older records stay as they are.
- The next `canon ingest-plans` records the changes of the briefs whose `Source:` line is a sentence, which it left out until now. In canon's own repository that is 195 changes. `canon status` then counts fewer dangling references, and the gate says the same as before.
- A canon older than 0.69 that writes the links of a change drops what `--replaced-by` recorded there. Upgrade every checkout first.

### Added

- `canon works list` and `canon works get` say `alreadyDone` of an open work nobody holds: `yes` with the works that did it, or `unknown` with the items canon could not look at. `canon works list --already-done` picks those that are. canon closes nothing (#452).
- `canon works searched <id>` records what was looked for after a work was opened, with `--closest`, or `--looked` and `--words`; `searchNotGiven` then drops that row (#458).
- `actor.session_origin` in verification, review and evidence records: `harness` when canon read the session id from the harness, `declared` when the caller gave it. A record without it reads as unknown, and nothing that passed before is refused. `canon workflows status` shows it beside each session, and a canon server records what its client says (#379, #454).
- `canon changes link <change> --replaced-by <other> --reason <why>` records that another change replaced this one, and `canon changes unlink --replaced-by` takes it off. `changes get`, `changes list` and `status` show it on both. The approvals and `gate check` stay as they are, and closing the change stays a person's decision (#450).
- `leftToExternalPlans` in the answer of `canon ingest-plans` names the briefs it leaves to an external plan, on every run, and says whether the plan is there (#451).

### Changed

- Only a `Source:` line that is one path of the repository points at an external plan. A refused `canon subjects adopt` says what to do for such a brief (#451).
- `canon briefs check` asks about more forms of deleting and contacting, such as `제거한`, `탈퇴` and `sms`, and no longer about lines that only hold the letters of one, such as `대응이 끊긴다` or `design output`. No form of `remove` is asked about (#434).
- `canon changes list` no longer works out the ledger again for each record it judges (#374).
- In a partial clone, a record on a commit the clone does not have reads `unknown`, as in a full clone, and canon no longer asks the remote for that commit on every read (#374).

### Fixed

- `canon evidence add --task`, `canon runs create --task` and `canon tasks done` find the task of a plan document in the commit the call names. On a server they answered `TASK_NOT_FOUND` (#444).
- A failed run of the evidence archive is tried again after 10 seconds, then after twice as long, up to an hour. It counted as the run of the day (#460).

## 0.68.0 (2026-12-28)

0.66.0 and 0.67.0 were not published on their own; what was made for them is in here.

A repository that moves to a server takes its vocabulary with it (`canon-0-68-import-vocabulary`, #443).

A fix is read once by somebody who did not write it before its blocker ships, and only a reviewer dismisses a finding (`canon-0-68-seen-before-shipping`, #438, #440).

Evidence knows the text it was recorded for: a scenario whose steps changed has to be tested again before it ships (`canon-0-68-seen-before-shipping`, #439).

canon speaks ATIP 2.1: a session commits the plan it was shown with `--commit` alone (`canon-0-63-remembered-plan`, `canon-0-63-atip-check-018`).

A machine signs in to a canon server with the identity its platform gives it, without a stored token (`canon-0-68-machine-sign-in`).

Three more gaps of the way to a server are closed (`canon-0-68-move-gaps`, #447, #448, #449).

canon says what became of the directives a team was given, from the works and items about them, counts a list of recommendations as built by evidence alone, and tells which milestones a work belongs to (`canon-0-67-directives`).

A repository can let a plan review that approved count for later edits of the brief, and a delegated approval no longer replaces a person's own (`canon-0-67-approvals`, #431, #416).

canon knows where an item of a design went when the design changes (`canon-0-66-milestones`).

`canon gate check` notices that the test behind a record was deleted or renamed, also where the report named no file (`canon-0-66-deleted-tests`, #417).

### Before you upgrade

- **A repository that a server imported before 0.68 has no `canon.project.yaml` there**, and takes any domain. Save it with `canon texts put canon.project.yaml` ([how](docs/remote/connect.md#a-repository-imported-without-its-vocabulary)).
- **Upgrade every checkout and every CI before the first `fixed` close or evidence with 0.68.** An older canon reads the new records and ignores what they add, so an older CI passes what 0.68 refuses: it asks for no look at a fix and does not see that evidence is of other steps. Evidence it records has no digest and is not judged, a finding it closes again is judged by the old rule, and a review it records is no look at a fix.
- A script that closes a finding as `rejected` or `deferred` without a role is refused with `FINDING_ROLE_DENIED` (exit 2). The reviewer runs it with `--as reviewer`; so does a person.
- `canon findings close` records the session of the harness it runs under when neither `--session` nor `CANON_SESSION` is given.
- Records written before 0.68 have no digest and are judged as before. No scenario turns red by upgrading.
- The first read after the upgrade rewrites the scenario index, which is not committed, to hold the digest of each scenario's steps.
- A canon older than 0.68 refuses a roadmap that has `design` on a milestone. Upgrade every checkout and CI that reads the roadmap first, and only then write it.
- **Upgrade every checkout and every CI before you write the new settings.** A canon older than 0.68 refuses a `canon.yaml` whose `items.sources` has `built_by`, `scenarios` or `open_while`. It does not know the new kind of record either, so upgrade before the first `canon directives mark` too.
- `--directive directive:41` is refused: the number stands alone, `--directive 41`. Records that have the prefix are read without it.
- A repository whose `.gitignore` leaves out `.canon/ledger/*` needs the line `!.canon/ledger/kind=directive_event/` before it can use `canon directives mark`, which refuses and names the line until it is there. A repository that uses no such line is told nothing.
- A canon older than 0.68 refuses a `canon.yaml` that has `roadmap.works` too.
- With a roadmap, the answers of `works list` and `works get` have the milestones of each work. With or without one, a row of `works list` also has when the work moved and what stands.
- Upgrade every checkout and every CI before you write `review_holds` in a `delegation:` entry too. A canon older than 0.68 reads the entry as invalid: it gives no authority, `canon status` names the unknown key, and `canon policy approve` refuses the policy. A person approves the changed policy.
- `canon briefs approve --delegated` on a brief a person approved is refused with `PERSON_APPROVED` (exit 2) while that approval holds. A script that ran it anyway can take the refusal as "already approved".
- A repository whose `.gitignore` leaves out `.canon/ledger/*` needs the line `!.canon/ledger/kind=item_event/`. `canon init` and `canon migrate` add it, and `canon init-check` says when it is missing.
- A repository with `items.sources` whose CI runs `canon gate check --diff` now fails on a change that takes an item away without saying where it went. `canon items replace --moved --diff <base>..<head>` says it for sections that only moved.
- A canon older than 0.68 refuses a roadmap that has `links.items`, `links.works`, `stages`, `stage` or `lacks`. Upgrade every checkout and CI that reads the roadmap first, and only then write these members.
- **Read the `missing_tests` advisory of `canon gate check`.** A repository that was green stays green: what 0.68 finds is an advisory until you ask for more. `canon gate check --json` lists every scenario; record fresh evidence or retire it.
- **Then set `test_targets: {mode: require}`** in `.canon/policy.yaml` and run `canon policy approve`, to make a missing test `stale-evidence`. Upgrade every checkout and CI first: an older canon refuses a policy with this key.

### Added

- A milestone of `spec/roadmap.json` may name the documents that explain it in `design`, each `<path>.md` or `<path>.md#<section>`. `canon milestones get` shows them and no state counts them. `canon roadmap check` tells a document or section that is not there under `advisories` (`ROADMAP_DESIGN_NOT_FOUND`) and does not fail for it.
- `leftInProduct` in the answer of `canon-server import`: the plan and `learn` folders that `canon.yaml` names outside `.canon/`, which the server does not have.
- `canon.project.yaml` is a settings text of `canon texts list`, `get` and `put`. On a server its `vocabDir` stays inside the repository.
- **`workloadIssuers`**, a server setting, lists the issuers and Kubernetes namespaces whose pods get in, and the repositories each reaches. The chart mounts the server's own token and the cluster's CA when the settings name them.
- **`CANON_TOKEN_FILE`** names a file with the pod's token. canon reads it for each request and sends it only to the server it was made for.
- A pod may do what an agent token may, except `canon purge --kind run`. The records name it `pod:<namespace>/<pod>`.
- `canon status` and the next step after a write run the checks of `canon subjects move <id> --to shipped` before they name it (#441). When something stands against the move, its first reason and the command that takes the step are named, with the number of the others: a pending workflow step as `canon workflows done`, one that waits for its verification as `canon workflows verify`. Only a subject with nothing else to do is asked.
- The warning `REVIEW_FIX_ABSENT`: the commit a review names does not contain the fix it is the look at. The review is recorded and counts.
- `first_fixed` in a finding's record: when it was first closed `fixed`, by whom, and whether that was the look. Later closes keep it. `fixes_seen` in a review's record: the blockers whose fix it is the look at, each with the time of its first close.
- `canon directives list <number>…` says of each directive you name whether it is `in_work`, `done`, `settled`, `answered`, `nothing`, `open` or `unknown`, with the works and the line that say so and when it last moved. `--left` shows those that are `open`, `settled` or `unknown`, and `--directive-state` those in one state. A long list goes into a request document. canon keeps no list of directives and no word of what they say. `canon directives get` shows all that one state stands on; it takes `41/2` as the id `41~2`.
- A number that ends in `/<n>` is the nth thing a directive asks for, and is followed on its own. A finished work on the whole directive finishes none of them.
- `canon directives mark` says what no work can say: `settled --into <item>`, `answered --decision <reference>`, `nothing --reason <why>`, and `open --reason <why>` to open it again. A settled directive is done by itself once each item is built after that line. Each is one record of the new kind `directive_event`.
- On a canon server the works, lines and items of all repositories count. Where something could not be read the state is `unknown`: each line says how many things that are, and the answer names each once; of one the caller may not read it says only that there is one, and only when that repository names the number.
- A `json` source of `items.sources` can say what its entries are built by. `scenarios: <member>` lists the scenarios of an entry, and a brief that names `<source>#<id>` puts its scenarios below it. `built_by: scenarios` builds an entry by the evidence of its scenarios alone: finished works and survey rows are shown and are no ground, evidence the gate refuses as stale is none, and a test the gate only says is missing counts. `open_while: <member>` keeps an entry open while that member says what is still missing. `canon items list` names what holds such an entry back as `rowEvidence`, and `canon gate check` tells, without failing, of an id that is no scenario (`unknown_scenarios`).
- `canon works list` and `works get` name the milestones of a work: those whose roadmap names it or counts an item it is about, scenarios below a named item included. `milestonesUnknown` says when not everything was read; neither command waits for another repository to be read. `canon works list --milestone <id|none|unknown>` picks, `<owner/name>:<id>` for a milestone of another repository; an id no roadmap has is refused.
- `roadmap.works: require` in `canon.yaml`: `canon works open` and `works describe` refuse a work of no milestone with `WORK_MILESTONE_REQUIRED` until `--off-roadmap <reason>` says why; `works get` shows the reason.
- Each row of `canon works list` has `movedAt` and the `waits` that stand, and a question, wait or block says `at`, when it was asked or began. They belong to the work on a board of works, which this release does not build: they come ahead of it, for a screen that reads the list often.
- `review_holds: later-edits` in a `delegation:` entry with `requires: clean-plan-review` (#431): a plan review that approved counts for every later edit of the brief until its change ends. `canon briefs approve --delegated` is refused with `EDITS_UNSHOWN` until the call names the digest of the text read, and tells the sections changed since the review; `canon briefs get` lists them, and `canon briefs get --body` warns with `BRIEF_EDITED_SINCE_REVIEW`. The approval record keeps the digest reviewed, the digest approved and the sections changed. An edit that adds a value to `touches`, leaves the brief without `touches`, or adds a passage about deleting or contacting, or changes the item or the step one stands in, needs a new review (`EDITS_NEED_REVIEW`), and so does a `blocker` closed as `fixed` after the review (`OPEN_BLOCKER`); canon does not search the text for spending or for a person's hands. A blocker a later approving review settled stays settled for `canon gate check` through the edits that need no new review. Without the line, or with `this-text`, reviews count as before.
- The holder of a work about an item that was marked changed or dropped is told once, with its next answer; `works open` and `works list` say nothing of it. For a work recorded in another repository of the server what there is to say is kept, so that whoever holds the work at his next call hears it, also when nobody held it as the line was written; it is not said to a caller who may not read the repository of the item. A `retired` mark in another repository is told to nobody.
- `briefs check`, `briefs get` and the approval record show a line of `Decisions this replaces` that does not read `<record>: <the answer then>`, and `works hand` names which of `Next`, `Facts`, `Changes` and `References` the brief lacks. Neither refuses anything.
- `canon items replace` says where an item went: `--same` when only its name or place changed, `--changed`, `--split` or `--dropped` with a decision. `--source` drops a whole source that is gone. `--diff <base>..<head>` names the range an item left in when the default branch has that change already. `canon items defer` puts an item off until a day is over. `canon items mark` says that there is nothing to build, that an item means something else now, or that somebody looked at it since. Each is one record of the new kind `item_event`.
- `canon items list` knows six states instead of three: `dropped`, `note` and `deferred` are new, for the option `--item-state` too. `grounds` names what a state stands on, and `notLookedAtSince` the works and scenarios nobody looked at since the item changed.
- `canon gate check --diff <base>..<head>` compares the items of both commits. It refuses an id that is gone with no line and no retired mark (`ITEM_GONE_UNSAID`) and a gone id on an item again (`ITEM_ID_REUSED`), and tells, without failing, what a milestone names no more and the sentences and table rows of a section that are in no item file any more, listing a section only when it lost more than a tenth of its own and counting what the others lost.
- `canon items replace --moved --diff <base>..<head>` writes the `same` lines of the sections that moved to exactly one place. With `--dry-run`, every form of `items replace` says what it would write and writes nothing.
- `canon items replace --source <id> --back` says that the items of a dropped source that is in the settings again are back, in one call.
- `canon milestones list` and `canon milestones get` compute the state of each milestone of `spec/roadmap.json` (`planned`, `in_progress`, `done`, `unknown`) from the first of these it names: items, works and chains, subjects and changes, a release. `get` names what is left with what each state stands on. The new members `links.items` and `links.works` are optional. `canon roadmap check` reports an item id that leads to no item, and calls a work id none only on a server that read every repository; elsewhere it lists it as not checked.
- `spec/roadmap.json` may say the stages of a product (`stages`, each with `id`, `title` and an optional `held: {basis}`), the `stage` of a milestone and, in one line, what it `lacks`. All three are optional and canon computes nothing from them. `canon roadmap check` reports a `stage` that no stage has as `ROADMAP_UNKNOWN_STAGE`.
- A test of a `cargo nextest` report, which names no file, is looked up by name among the `.rs` files of the package the report names. Until now such evidence was never checked.
- The `untold_tests` advisory counts the scenarios whose test canon could not look up (another runner's report that names no file, a name only a macro writes, a test that moved to another package). It never fails the check.
- A record that names a Rust file is also reported when its function's name is now only part of a longer one (`adds_items` renamed to `adds_items_twice`).

### Changed

- **Writing evidence and reviews opens the records they turn on** (#374). `canon evidence add`, `add-all`, `audit` and `canon reviews scenario`, `change` take the records of the subjects concerned, told apart by the index under `.canon/index/`; the number of a new record, every refusal and every answer are as before. `add-all` still reads all evidence and every scenario, since it lists the scenarios its reports do not name. The first write after the upgrade reads the archived records once.
- `canon changes list` keeps the code trees it works out, `canon tasks done` reads only what names the task, `canon report` parses each record once, and `canon plugins sync` writes its files to disk together. Their answers are as before.
- `canon gate check --pull-request` builds the code tree once and opens no other change's record to say which parts of the linked changes do not read, and a check reads the policy once however many scenarios its index is behind by. Their answers are as before.
- A vocabulary plugin's `exports` name files and folders below the plugin's folder, links followed (`E-PLUGIN-EXPORT-OUTSIDE`), in local mode too. On a server the loader reads no `vocabDir` outside the repository's folder or in `.git`.
- **`texts get` reads many texts in one call** (#447): ids as arguments, or `--input` with an array or NDJSON of them, which is one request also to a server. `data.texts` has one entry for each in the order asked, the text or its `error` (`TEXT_NOT_FOUND`, `TEXT_INVALID`); a page holds up to 8 MiB of text, and `--limit` and `--cursor` page as other reads do. One id answers as before. It answered `BATCH_UNSUPPORTED`.
- The canon block `canon init` writes in `AGENTS.md` has a blank line after its opening marker, as Prettier and oxfmt leave it (#448). `init` writes a block of an earlier canon again once.
- `canon migrate` and `canon-server import` remove a record file whose name is not that of its content when a file of the right name is byte-equal to it, count it among the doubled records and name it (#449); it failed the gate after the import. One no file of the right name equals stays and is named by the warning `RECORD_MISNAMED`; an evidence file of that sort stops the migration with `MIGRATION_INVALID` as before.
- `canon-server import` takes `canon.project.yaml` and a `vocabDir` outside `.canon/`, `files` counts them and `export` gives them back. It refuses a `vocabDir` that is not a folder inside the repository. The pull request that connects a repository deletes both from the product.
- **A blocker closed `fixed` waits for one review of the fix, besides the new evidence** (#438). One signed `canon reviews scenario` after the close, of a scenario the blocker is about, settles it; `canon reviews change` does for a chore. The reviewer never recorded evidence of that scenario, superseded evidence included, and did not close the blocker, by actor or session. A reviewer that recorded no evidence and closes the blocker itself, with the role declared, has looked already. Evidence and review count in either order, and one review settles several blockers. A look is decided when it is recorded, written on the record and stands: none is asked a second time, whatever is recorded, edited, moved or deleted later. So whoever looked does not record the first new evidence the blocker waits for: `canon evidence add` refuses it (`EVIDENCE_DENIED`, reason `SELF_REVIEW`), and `evidence add-all` skips that scenario (`data.lookSkipped`, `EVIDENCE_SCENARIO_SKIPPED`), until somebody else or CI has recorded it. `canon gate check`, `canon status` and the refused `canon subjects move` name the fix commit and the command.
- A blocker of a brief review is settled by a later approving brief review, as before. New evidence settles it only together with that look.
- Blockers closed before 0.68 are judged as before. There is no new setting: the look is asked where `require_review` and `block_on_findings` are on, `distinct_actor: false` compares nobody, and `--override-reason` waives it.
- `canon status` shows the close of an open blocker to the role that fixes it: the planner for a blocker of a brief review, the implementer for any other (#442). It was shown to the reviewer alone.
- **`rejected` and `deferred` need the reviewer's role** (#440): a call that declares none is refused like one that declares another. Even as reviewer, the session that recorded the evidence cannot dismiss a blocker that another session raised (reason `SELF_REVIEW`); its own findings, and those below `blocker`, it can. `fixed` needs no role, as before.
- The same review at the same commit is written again, no longer `unchanged`, when a blocker it is about was closed `fixed` in between.
- An evidence record holds `steps_digest`, a digest of the steps of its scenario: the inherited `Background`, `Given`, `When`, `Then`, tables, doc strings and `Examples`. The title, description, tags, comments and layout are no part of it. With `--rev <commit>` it is taken from the text at that commit, or from the text as it stands when that commit has none that reads. A canon server always takes the text it holds.
- The newest verification evidence of a scenario with another digest than the text has now is `stale-evidence`, `reason` `steps_changed`: `canon gate check` fails on it where `spec_coverage` requires evidence (its `scope` and `exclude_lanes`), `subjects move --to shipped` refuses it and `--override-reason` does not waive it, and `canon status` names the `evidence add` to run. `staleness.mode` does not switch it off. Setting the text back makes it hold again.
- `canon reviews scenario` on such a scenario records the review and warns with `EVIDENCE_STALE` that the evidence is older than the text.
- A session commits the plan it was shown with `--commit` alone (`canon-0-63-remembered-plan`). A preview notes its plan for the session (`CANON_SESSION`, else the harness's own), and `--commit` without `--plan-digest` carries it out, once. Applies to `purge`, `ledger compact`, `artifacts prune`, `migrate`, `migrate-revert`, `workflows retire` and `findings settle`.

  | | 0.65 | Now |
  |---|---|---|
  | `meta.contractVersion` | `2.0` | `2.1` |
  | `--commit` without `--plan-digest` | always `INPUT_INVALID` `CONSTRAINT` at `/planDigest` | that only where this session was shown no plan of the request |
  | the commit step printed after a preview | names `--plan-digest` | leaves it out where the plan is noted; keeps it without a session, outside git and on a canon server. `data.planDigest` stays |
  | the plan changed after a `--commit` without digest was previewed | — | `PLAN_STALE` at `/commit` |
  | effect of `workflows retire` and `findings settle`, which cannot be undone | `write` | `destructive`; a harness that confirms destructive operations may now ask |
  | their stale `--plan-digest` | `WORKFLOW_RETIRE_CONFLICT` or `FINDING_CONFLICT`, reason `PLAN_STALE` | `PLAN_STALE` |
  | `meta.next` of their preview | empty | the commit step, also when `findings settle` has nothing to settle |
  | the schema of these commands | `commit` requires `planDigest` | `planMemory`; `commit` does not require it |

- Where only the words of a decision (`--reason`, `--rationale`, `--approver`, the relay options) are added at the commit, the refusal gives the finished call, with the digest the preview showed.

- A malformed command line has one refusal (`canon-0-63-atip-check-018`): `INPUT_INVALID`, reason `SYNTAX`, `field` `""`, a hint at the operation's schema, and no value the caller sent. All exit 2 as before. Write a value that starts with `-`, a negative number included, joined to its option: `--option=value`.

  | Command line | 0.65 | Now |
  |---|---|---|
  | an option that takes a value is given none | `INVALID_VALUE` at the option | `SYNTAX` at `""` |
  | an option that takes one value is given twice | `CONSTRAINT` at the option | `SYNTAX` at `""` |
  | a value is joined to a switch | `SYNTAX` at the switch | `SYNTAX` at `""` |
  | a value given apart starts with `-` | refused at `""` or at the option | `SYNTAX` at `""` |

- An option and no command (`canon changes --bogus`, `canon findings --repo`) is `OPERATION_REQUIRED`, not `INPUT_INVALID` `UNKNOWN_ARGUMENT`.
- A switch given twice is accepted and means what it means once.
- An unknown option, a short one (`-z`) too, is `INPUT_INVALID` `UNKNOWN_ARGUMENT` at the option.
- A `canon roadmap check` that finds violations answers `ok: false` with `ROADMAP_CHECK_FAILED` and the report in `data` (exit 1 as before; it answered `ok: true`).
- `canon findings settle --commit` with nothing left to settle is `PLAN_STALE` for a digest that is not that empty plan's, so a repeat of the commit that settled them is refused; it answered ok.
- `--plan-digest ""` is `INPUT_INVALID` at `/planDigest`; it committed the plan the session was shown.
- The preview of `artifacts prune` with nothing to delete leads `meta.next` with the commit of the empty plan, as every preview does.
- The commit step after a preview of `workflows retire` and `findings settle` no longer carries an actor or session that only the environment gave.
- `canon roadmap check` fails with `ROADMAP_MISSING` (exit 1) when `canon.yaml` configures a roadmap whose file is missing. `canon gate check` passes as before and names the file in an advisory (`roadmap_missing`); with `roadmap.require_present` it still fails.
- A command about one change (`changes get`, `briefs get`, `briefs check`, `findings create`, `findings close`, `workflows status`, `reviews brief`) opens the records of that change, and a write also those of the subjects the change belongs to, instead of every record in the repository (#374). What canon answers is as before. To know which files to open, canon keeps derived files in `.canon/index/`, which git ignores: never commit them. The first call after a clone or an upgrade opens every record once, and so does the next call after the files are deleted.
- An item is `built` also when every scenario right below it has evidence and a review and its change shipped, or when the last survey says it is done and gives a proof. Before, only a finished work counted.

### Fixed

- A delegated approval replaced a person's own approval of the same brief and said nothing of it (#416). It is refused with `PERSON_APPROVED`, which names the person and the time, and nothing is written for any brief of the call. A person still replaces their own answer or a delegated one with `--approver`.
- A delegated decision went on when an approval record of the change did not read, so it could replace a person's approval nobody saw. It is refused with `RECORD_CORRUPT`, which names the file; a person is only warned.
- `canon briefs approve --delegated` did not see a `blocker` recorded with `--no-promote` and not promoted yet. It counts as open now (`OPEN_BLOCKER`).
- `canon briefs approve` read the brief more than once, so a file saved in that moment could be approved under a `--digest` of the text before. It reads the brief once.
- `canon evidence add` and `canon evidence approval-payload` answered `COMMIT_REQUIRED` for a `canon.yaml` the system refuses to read, and pointed at git. They answer `CONFIG_DENIED`, as every other reader of the file does.
- A canon server reads several files named in one `Canon-File` header with commas between them. A proxy may join the lines of one header like that, and the call was refused with `INPUT_INVALID`.
- A refusal by a relay in front of a canon server is told in the relay's own words, as `REMOTE_CALL_DENIED` with its hint. canon said before that another version had to be installed.
- With `storage.attachments: lfs` a canon server that started on an empty or a copied volume no longer moves the files from before git LFS there with its next write. [Attached files](docs/remote/records-host.md#attached-files) says how to switch it on and off.
- `canon-server create --closed`, and `canon-server restore` of a closed repository, no longer leave it open when the server that runs finds its records on the git host while it is being made.
- Reads of works on a volume that was just filled from the git host no longer stay about four times slower until somebody writes there. There is nothing to do: the server's first read after the upgrade puts an older volume right.
- `canon briefs approve` refuses a read-only `.canon/ledger/kind=change_state/` before anything is written, with `WRITE_DENIED` (exit 2), as it does a read-only `brief.md`. Before, the write itself failed with `BRIEF_WRITE_FAILED` (exit 1).

## 0.65.1 (2026-12-28)

A fix opened without saying what there is already says so (`canon-0-68-unsearched-works`, #453): the answer of `canon works open` warns `WORK_SEARCH_NOT_GIVEN`, `canon works get` and each row of `canon works list` have `searchNotGiven`, and `canon works list --search-not-given` picks such works. The work is opened as before.

One issue is one item, however it is spelled (`canon-0-68-unsearched-works`, #455): `canon works` reads `<owner/name>#<number>` and the address of an issue or pull request on github.com as `<owner/name>:issues#<number>`, at opening, describing, searching and in filters, and answers show that spelling. Records are not rewritten; a work already recorded in another spelling is found too. Where no source of items is named `issues`, the number is taken as an item canon could not look at, also for a repository the server holds; it was refused with `ITEM_NOT_FOUND`.

### Fixed

- **A server that fetches a repository's records back from the git host says so** (#446): every call to it answers a retryable `UPSTREAM_UNAVAILABLE` with the reason `RECORDS_FETCHING`, or `RECORDS_FETCH_FAILED` after a fetch that failed, where it answered `REPOSITORY_NOT_FOUND` with the hint to import. The hint of `REPOSITORY_NOT_FOUND` names `canon-server restore` beside `import`.
- The first push of a large repository to the git host of the records is no longer given up after 20 seconds in which the host says nothing (#456).

## 0.65.0 (2026-12-27)

A team can bring the works of another tool into canon and go on with them (`canon-0-65-moving-in`).

### Before you upgrade

- **Nothing to migrate.** Records and settings of 0.64 are read as they are, and clients of 0.64 go on working with a server of 0.65.
- **Going back is one step more** once the server's settings name a repository under `repositories`: canon 0.64 does not start with that key. The [guide](docs/remote/without-code.md) has the order.

### Added

- `canon works describe` says what a work that came from another tool is about and delivers, and compares it with the others. Such a work is claimed, saved and released as it is; `works hand` and `works close` refuse it with `WORK_DESCRIPTION_REQUIRED` until then.
- `canon works open --for-repository <owner/name>` in a repository of a server that has records and no code: works for repositories the server does not have, and with `none` works about a directive (`directive:<number>`) or an address.
- `canon works list` tells of each work when it was opened, its former ids, its directives, its receiver, its last call, its branches, when and why it was let go of, how often another session took it, and which of its waits are over. `--receiver` and `--for-repository` choose; several repositories may be named.
- `canon works release --note` says why, and whoever claims the work next is told. `canon works wait --until` says when the wait ends.
- A canon server can hold [a repository without code](docs/remote/without-code.md): `repositories: [{name: acme/work, code: none}]` in its settings, made with `canon-server create`. With `--closed` every call on it is refused with the reason `MOVING_IN` until `canon-server open`. Meanwhile `canon-server import-works --input <file>` brings in the works of another tool, all of them or none, and with `--dry-run` compares the file with what is there.
- `canon works-index --afresh`, for a canon server: it forgets first what the database has of the repository.
- `canon works-import`, for a canon server: it brings in a file of works, all of them or none, and names each line that is wrong.
- `canon works claim`, `take-over`, `hand`, `ask` and `close` wait up to 5 minutes for a canon server that is away for a moment, and are recorded once. `--no-wait` fails at once.
- While the server is away `canon works get` gives the copy your machine has of a work you hold, and says from when it is (`WORK_COPY`). In every answer `rowsLeft` names the rows that are left.

### Changed

- In the answers of `works get` and `works claim`, `brief.to` is left out when a brief was for nobody in particular, which only a work from another tool can have.

### Fixed

- A canon server answers reads of a repository while several agents write into it without a gap. Before, a read waited until the writes stopped, and failed after 150 seconds.
- A read waits for one or two writes of its repository, however many stand in the queue. With 33 works taken over at once a `canon works get` took half a minute.
- On a server a `canon works` call no longer fails with `WORKS_DB_UNAVAILABLE` because another agent wrote to a work while the call was reading it. In a busy minute about one list in 24 failed so.
- `canon works save` on a server no longer keeps the other calls of its repository waiting. The server takes 128 calls at once, 32 before, so sessions that end together and each save and release many works are not told to come again.

## 0.64.0 (2026-12-25)

canon knows who does what: `canon works` opens a work on a part of your design, says who holds it, and keeps what came of it, so two agents do not do the same thing unasked (`canon-0-64-works`). Nothing you use today needs it.

### Before you upgrade

- **Run `canon migrate` once**, then `canon migrate --commit --plan-digest <digest>`. It adds `.canon/works.db*` to `.gitignore` and takes `handoff_templates` out of `canon.yaml`. A `canon.yaml` that still has that key is refused with `CONFIG_INVALID`.
- **On a server** whoever runs it runs `canon-server migrate --repository <owner/name>`; or take the key out yourself with `canon texts get canon.yaml` and `canon texts put canon.yaml`.
- **Upgrade every checkout and CI before you add `items:` or `works:` to `canon.yaml`.** An older canon refuses a file with these keys.
- **Run `canon skills-install`**, so that agents get the guide of this version.

To use works, name the files of your design under `items.sources` in `canon.yaml` and give their headings ids (`## Login {#login}`). `canon skills get canon-works` has the steps.

### Added

- `canon works search`, `open` and `close`: find what exists, say what you do, record the result. A small fix is one line to open and one to close. `open` is refused with `WORK_ANSWER_REQUIRED` until you say how your work stands to an open or withdrawn one on the same item, and with `WORK_REOPEN_REASON_REQUIRED` until you say why a finished result is opened again.
- `canon works claim`, `save`, `hand`, `take-over` and `release` pass a work from one agent to the next, with a brief. `ask`, `wait`, `block` and `settle` record what it waits for. A hold is free for others after 24 hours without a call of its session (`works.silent_after_hours`). Without a server it is known in one folder.
- `canon items list` shows what a work can be about and whether it is `open`, `in_work` or `built`: headings with an id, entries of JSON lists, scenarios, and ten standing subjects such as `standing#tests`. What was built before this version reads as `open`.
- `canon works open` and `canon works save` lose nothing while a canon server is away. They fail with `REMOTE_UNAVAILABLE`, keep the opening or the draft on the machine, and the next `canon works` command that reaches the server sends it once. What is refused then stays: `canon works list --mine` shows it in `kept`, and `canon works withdraw <id>` gives it up. A draft that is refused because somebody took over the work stays too.

### Changed

- The record kind `work_event` takes the place of `handoff`, and `--kind handoff` is refused. canon 0.63 wrote no `handoff` record. Older rows of that kind stay in `.canon/progress.db`, where nothing reads them; `canon migrate` counts them.

### Removed

- `handoff_templates` in `canon.yaml`, and in canon's own vocabulary the directives `handoff-dev`, `handoff-design`, `handoff-content` and `handoff-test` and the enum `handoff-domain`. No command used them.
- The `handoff` adapter of `canon ingest-records`, which never led to a verdict. The answer (schema version 3.1) has no `handoff` in `adapters` and no `progressStore`, and the text has no `progress store:` line.

### Fixed

- A test that proves several scenarios gives each of them a record (`canon-0-64-title-ids`, #426). A title may start with several dotted ids, with only spaces and commas between them (`cart.add.04, cart.add.05: a blank title is refused`), and a Cucumber scenario may have a tag for each. `canon evidence add-all` read the first id alone and said nothing of the others; now each one that is not indexed is named as skipped too. A failure of such a test counts against every scenario it names. An id later in a title is still only a mention.

### Contributors

- Building canon from source takes Rust 1.100.1.

## 0.63.1 (2026-12-25)

One run that records evidence, such as `canon evidence add-all`, writes one file, however many scenarios it covers (`canon-0-63-1-evidence-storage`). Before, each scenario had a file of its own, and a large repository collected tens of thousands. In canon's own repository 71,180 evidence files become 377, and `canon status` and `canon gate check` use less CPU and memory. A canon server takes videos and pictures, moves old evidence out of the way, and answers calls that come together one after the other instead of failing them all. A delegated approval looks at more before it approves; a person's own approval waits for none of it.

### Before you upgrade

- **Every repository with records needs `canon migrate` once.** Until then every command that reads or writes records answers `MIGRATION_REQUIRED`, `canon gate promote` included. Run `canon migrate`, then `canon migrate --commit --plan-digest <digest>`, and again as long as it names a next run. A repository older than 0.58 needs one run more than before. `.canon/format` then says `0.63.1`.
- **On an open branch run `canon migrate` first, then merge the main branch.** If you merged first and have a conflict, keep the evidence files of both sides and run `canon migrate`. Records that stand in two files count once.
- **On a server** whoever runs it runs `canon-server migrate --repository <owner/name>` once for each repository. `canon-server import` does it by itself.
- **Staged records written before 0.58:** run `canon gate promote` with canon 0.63.0 or the version that staged them, before you upgrade.
- **Upgrade every checkout and CI together.** An older canon refuses the new layout and a workflow definition with `notNeededWhen`, does not count a waiver recorded with `--one-pr`, and still fails two workflow events with one number.
- **Someone relied on `canon briefs approve` to renew the approval of the policy:** a person now runs `canon policy approve` once after each change of `.canon/policy.yaml`.
- **A policy with `untouched` in its `delegation:`** asks more of a delegated approval from now on: see Changed.

### Changed

Records:

- Evidence lies in `kind=evidence/month=<yyyy-mm>/<time>_<digest>.jsonl`, one record a line. The records, their digests and their signatures stay as they are. Reviews lie in `kind=review/area=<area>/` and findings in `kind=finding/change=<change>/`.
- All records of one command name the same file: `staged`, `committed` and the `wrote` and `staged` lines show one path for each of them.
- `canon status --json`: `inputs` lists the new files, and its digest is of those. Nothing else in the answer changes.
- `canon gate check` names a line that does not read as `<file>:<line>`.
- A staged evidence file is promoted whole or not at all: one record that is refused keeps the others of its file staged.

Approvals:

- `canon briefs approve` never approves a policy that changed since its approval, on any path (`canon-0-63-1-policy-alone`). The brief is approved, `policyApproved` is false, and the call says that the policy needs its own approval: run `canon policy approve`. A policy that was never approved is still approved with the first brief on the command line.
- A delegated approval waits for every open blocker of every plan review of the change, also of one that read an older text of the brief, and of an archived one (`canon-0-63-1-open-blockers`, #370). It counted only the reviews of the text as it is now. Fix what each names and close it (`canon findings close <id> --disposition fixed`, which the author may do for its own brief, as before), or a reviewer closes it as rejected. A person's approval is not held.
- A delegated approval is refused with the reason `SAME_SESSION` when it is made in the session that recorded the plan review it rests on, whatever the two actor names are, and when that review names no session (`canon-0-63-1-review-session`). Another session approves, or an independent reviewer records a new plan review. Approvals already recorded are not judged again.
- Where the policy keeps `deletion` or `contact` out of a delegation (`untouched`), a delegated approval asks about each line of the brief that speaks of it (`canon-0-63-1-delegated-words`). The brief answers with the kind in `touches`, or with a `waive` entry that names the line and gives a reason, and a plan review by another session reads the answer. Until then the refusal is `UNANSWERED_WORDS` and quotes the lines. `canon briefs check` names them beforehand, and `canon reviews brief` shows the reviewer each one with its answer. `briefs.risk_words` in the policy replaces the words.
- `canon changes create` writes an empty `touches:` into a new brief. The planner fills it, with `[]` for nothing; `canon briefs check` names it until then.

Workflows:

- `canon gate check` no longer fails on two events of one change with one sequence number. Every clone reads them in one order: verifications and first settlements before what settles a step anew, a skip before a done, then the time written and the event id. What was recorded beside a new round of an earlier step is reopened by it.
- Where one of two such records replaces the other (one step settled twice, or two scale judgements, of which the heavier level counts), `canon workflows status` lists both writers, which record counts and the call that records the other (`data.concurrent`, `schemaVersion` 1.2), and `canon gate check` says it in an advisory (`concurrent_events`).
- A new `verify` names the `done` its writer read (`verifies`) and counts for that `done` alone. Earlier ones name none and count as before.
- `canon gate check` judges evidence, independence, sessions and roles on the records of the current round of each step, so a `done`, `skip` or verification that a reopening or a new `done` ended no longer fails it. A later pass still does not hide an earlier one by the writer of the `done`.
- One case that passed now fails: a step recorded `done` in one clone and, with a lower number, `done` and verified in another, where the verification has the highest number of the three. The `done` with the higher number counts and was never verified; `canon workflows status` names the call that verifies it.

Reading:

- A context pack reads the git objects a checkout borrows in `GIT_ALTERNATE_OBJECT_DIRECTORIES`, and names in `repo.unread` (and in the text answer) each changed file git could not read, with git's message less machine paths and secrets (`canon-0-63-1-pack-says-unread`, #409). Such a tree is not recorded as clean; the pack is made and a run starts. The state digest of a tree with uncommitted changes differs once from an earlier release's. 0.62 reports a pack that carries `repo.unread` as changed.
- `canon status`, `canon gate check`, `canon changes list` and `canon changes get` ask git about all the base commits of evidence in two calls, where they started three git processes for each. What they answer is unchanged, but for the case below.
- In a history with commit dates that run backwards, git can count more commits since evidence than there are. Where `canon status`, `canon gate check`, `canon changes list` and `canon changes get` ask about two or more base commits at once, they now count them exactly, so evidence near `max_commits_behind` may no longer be stale there.

On a server:

- Calls that come together wait in one line (`canon-0-63-1-server-line`). As many run at once as the container has CPUs, fewer where its memory does not hold them, and each has its whole time once it starts. A call that finds no place within a minute is refused with `UPSTREAM_UNAVAILABLE`: nothing was run, and the same command can be run again. The [install page](docs/remote/install.md) names measured times.
- `testFile`, the paths in a report and the receipt of a workflow step name files of the call or of the code; a receipt may also be a file kept beside the change (`canon files put`). A signature, an evaluation and an approval file are read only when the call brought them.
- On a server `findings create --file-ref <path>:<lines>` quotes files of the code and records of the repository; any other path is refused with `FILE_REF_UNREADABLE`.
- `resolutionRev` is checked as `rev` is.
- A key sent again for an answer in another form is a conflict.
- A write that prints nothing is answered as an error, and nothing is written.

### Fixed

- A verdict that cannot be read no longer lets an older one count. While a line of the ledger's evidence does not read, `canon subjects move --to shipped` refuses and names the file and the line, and `--override-reason` does not waive it. An audit, an accepted divergence and a delegated approval, settlement or retirement refuse with `RECORD_CORRUPT`. A person's own approval of a brief goes on.
- While a line of the evidence does not read, `canon subjects move` into a status that requires a review is refused and names the line, as a ship is: canon cannot tell whether the reviewer is the one who recorded it. `--override-reason` does not waive it.
- A command that is killed while it writes evidence leaves nothing the gate complains about, and can be run again.
- On a server, evidence git gives no answer about makes `canon gate check` `unverifiable` under `staleness.mode: warn` too, and `canon changes get` calls its freshness `unknown`, not `stale`.
- The warning that evidence could not be checked against its commit names a record that is there.
- `canon-server import` names, in `otherBranches`, unlanded records in a spec or workflow root outside `.canon/` too; before, only `.canon/` was compared.
- The server waits the time GitHub names before it calls again, counted from GitHub's answer.
- `canon-server` answers again once connections close when it ran out of open files, and answers 408 to a request whose head began and did not arrive whole in time.
- `canon query --kind evidence --history` on a server waits at most 60 seconds for the old evidence and its turn together, and says so when other such queries have all the places.
- An empty volume is filled from the git host in seconds when the records name thousands of commits; before, each of them was flushed to the disk on its own.

### Added

- **Videos and pictures on a server.** With `storage.attachments: lfs` the files attached to evidence and reviews go to the git host's file store, before the record that names them: a file that does not arrive leaves no record, and the answer is `UPSTREAM_UNAVAILABLE`. `canon-server import` takes repositories whose attached files are in git LFS and names a file that is nowhere. Backups hold the files too. The image has `git-lfs`; a server you run without the image needs it on its `PATH`. See [Attached files](docs/remote/records-host.md#attached-files).
- The page of a change shows attached pictures and plays videos in place, and the server answers a request for a part of a file.
- `uploads.maxMib` in the server's settings: how large one file may be, 25 MiB unless you say otherwise. A proxy in front of the server must let as much through.
- `canon-server publish` also sends attached files the git host has lost, and fetches those the server does not have.
- **Old evidence in a DuckLake.** With `archive` in the server's settings, evidence that was superseded 30 days ago moves to an S3 bucket with a Postgres catalogue, and a summary stays in the records. `canon gate check` and `canon status` answer as before, also while the lake is down. `canon query --kind evidence --history` on the server shows the originals, or answers `UPSTREAM_UNAVAILABLE`. The number of files and the history of git stay as they are. `canon-server archive` runs the move by hand, and `--refill` fills a lost lake again. Without the setting nothing changes. It frees little room: 54.0 MB of canon's own evidence become 45.9 MB of summaries. The image has DuckDB for it and grows from 34 to 103 MB to download. See [Move old evidence to a DuckLake](docs/remote/archive.md).
- `canon-server migrate --repository <owner/name>` moves the records of a repository on the server, in one commit.
- `.canon/.gitattributes` with the line `*.jsonl -text`, written by `canon init`, `canon migrate`, `canon-server export` and the first write in a repository that has no records to move; commit it. Without it, git on a machine with `core.autocrlf` writes other line ends into evidence files, and canon refuses them. Lines of your own in the file are kept.
- A step of a workflow may set `notNeededWhen` (`canon-0-63-2-workflow-conditions`, #329, #372). `{ step }`: once that step is done in its place, unless this path was already recorded; the two paths never both close. `{ step, key, equals }`: once every artifact of that step's `done` and verifications holds the value; when in doubt the step is needed, and the refusal of its skip names the event whose receipt asks for it. Such a step is settled with nothing to record: status `not needed` (`not-needed` in JSON, with `decidedBy`), never counted as done.
- `canon workflows check` warns (`WORKFLOW_CONDITION_UNCHECKED`) when a condition can leave out a step with a `verify` or a `role`, and `workflows done` warns (`WORKFLOW_BOTH_PATHS`) when both paths are recorded.
- `canon workflows waive --one-pr` waives for one pull request (#371). `canon gate check --diff` counts it only in the pull request that adds it, and for the files a later one changes asks again; it still stands for the files the change's brief lists. Without `--diff` and at the move to `shipped` it counts like any waiver. A waiver without the option and a workflow file without `notNeededWhen` mean what they meant, and no record is rewritten.
- `evidence add-all` lists in `unnamed` (and the ten furthest behind in the text answer) the scenarios of the project that hold evidence and that no case of its reports named, each with how many commits HEAD is past its latest evidence; retired and superseded scenarios are left out, and git is asked once (`canon-0-63-1-unnamed-scenarios`, #222). Nothing new is refused.

### Known limits

- On a server, reading the whole evidence of a very large repository at once (`canon query --kind evidence --history` without `--since`) takes much of the server's memory: about 1.5 GB at 70,000 records. Give `--since`.
- A batch of `canon evidence add --input` is a run for each element, so it writes a file for each. `canon evidence add-all` writes one.

## 0.63.0 (2026-12-24)

canon can work as a server, and a client needs nothing local (`canon-0-63-server`, #412). A review written in an empty folder on one machine is read at once in an empty folder on another: no checkout, no git, no copy to sync. Without a server canon works as before.

The records of each repository you name in the server's settings live on a git host, such as Forgejo, in a repository of their own, and the server's folder is a copy of it (`canon-0-63-1-records-host`). A write is answered only when the host has it, so a server that loses its volume loses no answered write. A product's own repository does not grow with its records.

This is remote mode made new. The remote mode of 0.51 to 0.62, with a copy of the records in each checkout, branches and landing, is removed.

The first write in a fresh clone or worktree of a large repository takes seconds instead of minutes.

### Before you upgrade

- **You run the release candidate `0.63.0-rc.1`:** the size of a request body is limited; replace 0.63.0-rc.1 with 0.63.0.
- **You install `@monotide/canon@next`:** it still gives `0.63.0-rc.1`. Install `@monotide/canon@latest` or `@monotide/canon@0.63.0`.
- **You do not use remote mode:** your records and your work with them stay as they are. Three spellings are gone: `workflows show`, `-o` of `export` and `--from-ci` of `gate check`. See "Removed" below.
- **You use the old remote mode:** move first, with [Move from the old remote mode](docs/remote/migrate.md). Land the records of open branches with canon 0.62, install the new server beside the old one, and import. The import refuses while a branch holds records that never landed. The old host's repositories are archived, not deleted.
- A client before 0.63 and a server of 0.63, or the reverse, refuse each other with `REMOTE_SERVER_UNSUPPORTED`.
- Put only repositories that trust each other on one server.
- Name the git host and the repositories under `records` in the server's settings: [Keep the records on a git host](docs/remote/records-host.md). A repository you do not name there has its records on the server's volume alone, with the hourly backup.

### Added

- The canon server: the image `ghcr.io/monotide-haus/canon-server`, the chart `canon-remote`, and a setup for one machine to [try it](docs/remote/try.md). It judges and commits every write before it answers, and backs up every hour. It keeps at most 256 connections at a time.
- `records` in the server's settings: the git host and the repositories whose records live there. Each write is one commit on the host, and writes that wait share a push. While the host is down, reads answer from the last state it confirmed and say so, and writes are refused. When the host was put back to an older state, its records count, and the server keeps the commits that are missing there.
- `WRITE_CONFIRMATION_TIMEOUT`: the git host did not say whether it took a record. The same command run again records it once. "Nothing was written" is said only when it is certain.
- `canon records missing` lists the records that are missing after the git host was put back: [Records are missing](docs/remote/records-missing.md). `canon gate check` answers `unverifiable` for the changes they touch until the server's operator ends it, and a delegated approval, settlement or retirement on them waits until then. A person's own does not.
- `canon-server publish` puts the records on a git host that lost its branch, and `canon-server replaced` lists the missing writes and ends the notice.
- The commands that read and write records, and the gate, work on a server with `--server` and `--repository`, with `CANON_SERVER` and `CANON_REPOSITORY`, or with a `remote:` pointer in `canon.yaml`. `canon login` and `canon logout` keep the token. Commands of one machine are not run on a server, and answer `REMOTE_OPERATION_UNSUPPORTED`: `adapter-authorize`, `adapter-validate`, `dashboard`, `demo-init`, `demo-review`, `export`, `gate install-hooks`, `ingest-plans`, `ingest-records`, `migrate`, `migrate-revert`, `regime-show`, `selftest`, and the groups `context-packs`, `prompts`, `report` and `runs`.
- `canon changes get` and `canon changes list` answer everything about a change at once: brief, approval, reviews, findings, evidence, files and links. A part that cannot be read says so and is never reported as missing.
- `canon changes link` and `unlink` put a pull request, branch or commit on a change. `canon gate check --pull-request <n> --rev <commit>` judges the changes linked to it, at that commit.
- On a server, a review of a brief, and a finding of one, may leave out the commit: the server takes the tip of the default branch. The answer says which commit it took, and the record says that the server filled it in (`commit_defaulted`). Whatever judges code still has to name its commit.
- On a server, evidence whose commit the code host does not have is judged as in local mode: it is not stale, and `canon gate check`, also of a pull request, warns that it could not be checked (`base_missing`). This lets through imported evidence that names a commit that never existed: it passes with a warning, as in local mode today.
- `canon texts` reads and saves briefs, feature files, workflow definitions and settings whole. A save names the text that was read, and is refused when somebody changed it since.
- `canon files` keeps files with a change, such as design receipts and images.
- People read and approve briefs on the server's web pages, behind your single sign-on. The approval is in the name of who signed in, and is refused when the brief changed after the page was opened.
- `canon-server import` and `export` move a repository in and out, and compare every file.
- With your own GitHub App the server posts the gate's verdict as a check on each pull request. `canon-server github-app` makes the manifest: [Code access](docs/remote/code-access.md).

### Removed

- `canon remote …`, and `--branch` on the commands that record or read: every command asks the server, and no record belongs to a branch of the product.
- `--from-ci` of `canon gate check`: leave it out. It read the branch for the old remote mode, and is refused as an unknown option. `canon evidence add-all --from-ci` stays.
- `canon workflows show`: it is `canon workflows get`, as every command that reads one item (`canon-0-63-cli-grammar`, #385).
- `-o` of `canon export`: write `--output`. No option of canon has a one-letter form.

Each of the others stops with an error that names what to use now. `canon migrate` rewrites `workflows show` in the scripts it already rewrites, and lists the lines that type a removed option.

### Removed spellings (0.63)

<!-- canon:generated removed-063 begin -->
| 0.62.4 spelling | 0.63.0 spelling | What changed |
|---|---|---|
| `canon remote archive` | none | whoever runs the canon server decides what becomes of a repository |
| `canon remote check` | `canon status` | it answers from the server, or says why it cannot |
| `canon remote disable` | none | `canon-server export` gives a repository's folder back for local mode |
| `canon remote enable` | none | `canon-server import` takes a repository in, and a `remote:` block with `url` and `repository` in canon.yaml points at it |
| `canon remote exchange` | `canon login` | CI keeps a token of the server like everyone else |
| `canon remote get` | `canon status` | there is no copy; canon.yaml's `remote:` block names the server |
| `canon remote land` | none | records live on the server and need no landing |
| `canon remote login` | `canon login` | `--url` is `--server` |
| `canon remote logout` | `canon logout` | `--url` is `--server` |
| `canon remote publish` | none | a write is on the server when its command has answered |
| `canon remote sync` | `canon status` | there is no copy to sync: every command answers from the server |
| `--branch` on `canon artifacts store`, `canon briefs approve`, `canon briefs attribute`, `canon briefs get`, `canon changes create`, `canon changes defer`, `canon changes drop`, `canon changes reopen`, `canon context-packs create`, `canon divergences accept`, `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon evidence add`, `canon evidence add-all`, `canon evidence audit`, `canon features create`, `canon findings close`, `canon findings create`, `canon findings settle`, `canon gate check`, `canon gate install-hooks`, `canon gate promote`, `canon ingest-plans`, `canon ingest-records`, `canon plugins sync`, `canon policy approve`, `canon prompts create`, `canon reviews brief`, `canon reviews change`, `canon reviews scenario`, `canon scenarios create`, `canon scenarios retire`, `canon scenarios supersede`, `canon status`, `canon strategies promote`, `canon strategies rollback`, `canon subjects adopt`, `canon subjects create`, `canon subjects move`, `canon subjects unadopt`, `canon tasks done`, `canon workflows done`, `canon workflows judge`, `canon workflows retire`, `canon workflows skip`, `canon workflows verify`, `canon workflows waive` | none | records belong to no branch of the product repository |
| `canon workflows show` | `canon workflows get` | the same operand, options and answer |
| `-o` on `canon export` | `--output` | no option of canon has a short form |
<!-- canon:generated removed-063 end -->

### Changed

- The warning that evidence could not be checked against its commit (`STALENESS_UNRESOLVABLE` of `canon status`, the `staleness_unresolvable` advisory of `canon gate check`) names the record and the commit, by its first eight characters, so that a commit that never existed can be told from one deleted with its branch. A text names the first three and how many more; `--json` names all of them. Local mode too.
- The chart `canon-remote` holds the new server only. It refuses to upgrade a release that runs the old git host: install it under a new release name.
- `canon briefs approve --digest <change>=<digest>` from a person's own call is accepted and checked, in local mode too: the digest of an earlier text is refused (`BRIEF_PAGE_STALE`). Before, the flag itself was refused.
- `canon evidence add`, `add-all` and `audit` store a `--report junit:` file without the `hostname` attribute of its test suites, which names the machine the tests ran on (#411). The digest on the record is of the stored copy, so a report that named its machine gets another digest than before. Reports already stored stay as they are, and a file bound with `--artifact` is stored as it is: binding the same report both ways warns `REPORT_COPY_NAMES_MACHINE`.
- A write works out its `next:` from the subjects it touched alone, not from a whole `canon status`. In a generated repository of 26,000 records on one CPU, `canon evidence add` took 1.9 s instead of 9.0 s. What it answers is the same.
- canon waits for git without using the CPU. Commands that ask git often, such as `canon status`, take less time on a machine with one CPU.
- `canon gate check` names a record file in `.canon/ledger/` or `.canon/archive/` that it cannot read, once. It fails for reviews, findings, evidence and workflow events, and reports task, run, handoff, trajectory and other records that decide nothing as the advisory `record-unreadable`. Scenario, divergence, subject and change records and their states are judged and named only under a `spec_coverage` section, as before. A pull request's gate judges every review or finding file that is misnamed, whatever its name says. Restore such a file from git history before you upgrade a gate in CI.
- A delegated decision (`canon briefs approve --delegated`, and `findings settle` and `workflows retire` by a role) is refused with `RECORD_CORRUPT` while a review or finding record of the change cannot be read, or any such file is not named as its content computes. The refusal names the file. A person's own `canon briefs approve` goes through and warns of the file.
- `--feature` of `canon scenarios create` takes a `.feature` file below `kind=feature/` of a configured spec root, without `..`; links are followed. Its title and `--flow`, and the title of `canon features create`, are one line each.
- On a server, the places `canon.yaml` names for specs, workflows, learning, the roadmap, plans and the module map lie inside the repository. Another one is refused with `CONFIG_INVALID`, by an import too, and `canon texts put canon.yaml` mends it.

### Fixed

- The first command that writes in a fresh clone no longer syncs each scenario index file to the disk: on a busy disk a few thousand of them took many minutes. The index is made from the `.feature` files, so a file a crash cut short is made again. Records are synced as before.

## 0.62.4 (2026-12-24)

canon stops at records a newer canon wrote.

### Fixed

- A command that reads or writes records refuses a `.canon/format` this canon does not know, or an empty or unreadable one, with `MIGRATION_REQUIRED` and the hint to upgrade canon. Before, it read what it could and a write put its own, older format back into the file. `canon schema`, `canon skills`, `canon context`, `--help` and `--version` run as before, and so does a repository with an older format or none. `canon skills-install`, which runs at any format, and `canon init` do not write over a format canon does not know. canon 0.62.3 and earlier do not check.

## 0.62.3 (2026-12-24)

canon uses less memory and fewer processes, its text shows short numbers, and a pull request is asked for a workflow once.

- `canon gate check` holds each archived record once (`canon-0-62-2-fewer-reads`, #374), and a write of many items reads the records once (`canon-0-62-2-batch-one-process`, #374).
- `canon gate check --diff` asks for a required workflow once per pull request, and only of a change that can take it (`canon-0-62-2-workflow-demands`, #381, #347, #334, #326).

### Changed

- `canon dashboard` draws its Panels and Briefs pages with the rhei-ui design system, and the website takes its colours from it (`ui-on-rhei-ui`, #396). What the pages show and ask is as before.
- On the dashboard and the website, what appears fades in, what leaves fades out where it stood and what changes place glides there, without motion for a reader who asks for reduced motion (`ui-motion`, #399).
- A waiver, or every required step, recorded by a pull request on one of its changes answers a trigger for the whole pull request. A change whose brief `touches` lists a file of the trigger answers for itself, and a change keeps being asked for what it started. A waiver now speaks for the other changes too; the check names it and its rationale (`data.waivedRequirements`, and in the text).
- A pull request begins where its branch left `origin`'s default branch, so a later merge of that branch adds nothing to it. In a clone with an `origin` that records no default branch each change answers for itself: run `git remote set-head origin <default-branch>` in such a checkout, CI included. A change finished before the pull request is not asked again.
- A pull request with no change of its own that passed only on changes a merge brought in now fails.
- A command that writes a record (`findings create`, `evidence add`, `reviews`) asks git for less: whether the code differs from the last commit is read from the files that are code. A write of many items reads the last commit once and asks only what may have changed for each further item (`canon-0-62-2-batch-one-process`, #374). The code trees and `worktreeDirty` are the same as before. A batch of 21 findings takes 6.1 to 6.4 seconds in canon's own repository, down from 40 to 42 with the last commit read for each item, and 3.0 to 4.9 seconds in another large one, down from 13.9 to 15.
- A brief that names code is stopped where it is reviewed: `canon reviews brief --verdict approve` refuses a draft with a `prose.code-citation` finding or a waiver of that rule, and `--verdict revise` records as before. `canon briefs approve`, by a person, relayed or delegated, passes over both with the warning `BRIEF_CITATION_REVIEWED` when the newest plan review by someone who wrote no version of the brief approves its contract as it is now, so a brief reviewed before this version needs no edit and no second review (`canon-0-62-3-reviewed-briefs`). Without such a review both block as before.
- `canon briefs approve --relayed-via` and `canon reviews brief` no longer need `--digest` (`canon-0-62-2-machine-digests`). `canon briefs get <change> --body` notes which text it showed to which session, and the next call takes it: the same text is recorded as before, a changed one is refused. A review takes only the text its own session was shown. A relayed approval from a session that was shown none takes the text of the work tree when it was shown only one. `--digest` stays for a text shown on another host, and takes a digest by its first eight or more hex digits where the text it begins was shown here or is committed, and begins no other such text. Both answers name the brief's title beside the digest.
- The notes are kept in the git directory of the work tree and are never tracked. Outside git, or where they cannot be written, canon asks for the digest as before.
- Text answers show short values (`canon-0-62-3-short-numbers`): a commit or digest as its first 8 hex digits without `sha256:`, a review, run, event or strategy id as the first 8 hex of the SHA-256 of the id. Every command that names one of these takes 8 or more of those digits and records the long value; a number that names several is refused with the candidates. A short `--digest` counts only for a text shown here or committed, so outside git the `digest:` line of `canon briefs get --body` holds the whole digest. Records and `--json` keep the long values, and a plan digest, a command for git and a value pasted into a file stay whole.

### Fixed

- `canon gate check` opens each archived record once and no longer holds a second copy of an archived test result, or a whole record of a past migration or approval, so it uses less memory on a repository with a long history (`canon-0-62-2-fewer-reads`, #374). Its verdict, messages and exit code are as before.
- `canon gate check` orders the evidence history for its `alcoa+` line without writing out and hashing records at every comparison, only those that share a time and a generation, so it takes less processor time on a repository with a long history (`canon-0-62-2-fewer-reads`, #374). The line and `data.alcoa` are as before.
- A write that takes many items with `--input` runs them all in one process instead of starting canon once for each, so a record that was there before the batch is read once, not once for each item (`canon-0-62-2-batch-one-process`, #374). The report, the errors, the exit codes and the records written are as before, and each item still takes the write lock and gives it back.
- `canon status` works out the briefs of a subject, `canon.yaml` for the briefs and each approval once instead of again for every scenario and every part of the report, and asks git once about each commit that evidence names (`canon-0-62-2-status-cpu`, #374). In two large repositories it took 22 % and 34 % less CPU time than 0.62.1. Its answers are as before.
- canon reads the git objects a CI runner lends to a checkout in `GIT_ALTERNATE_OBJECT_DIRECTORIES` (`canon-0-62-2-borrowed-objects`, #313). It removed the variable before it ran git, so `canon gate check --diff` stopped with `GATE_DIFF_INVALID` and "unable to read tree" in a checkout that borrows its history. The variable only adds places to read objects from: the repository, commit and index a command works on stay those of the repository named, and canon writes where it wrote before. A workflow step that copies the value into `objects/info/alternates` is no longer needed. The context pack's reading of uncommitted changes ignores the variable as before, so lending changes no pack id.
- A command no longer leaves `.canon/progress.db-wal` and `-shm` behind now and then (#257). It opened more than one connection to `progress.db`, and two that closed at the same moment each left the files to the other. It now opens one.
- A trigger left unanswered because a change's subject is shipped names that change and says what to do, and `canon workflows waive` and `judge` warn when they write there (#347).
- A step that receives a handoff asks for `--from` only in a change that follows a handing workflow (#334), and never after a waiver of one (#326).
- `canon briefs check` and `approve` name a design path of `briefs.require_refs` that matches no tracked file, and the refusal of a brace pattern says that braces are not expanded (#402).
- A command that needs the code tree of a checkout whose every tracked file is excluded answers with the empty tree instead of `COMMIT_REQUIRED` (#398).
- The kept list of old brief texts is rebuilt when replace refs or grafts change, without a further git call when they did not (#398).
- Approving a `.canon/policy.yaml` that is no YAML document warns `POLICY_UNREADABLE` (#398).
- A refused citation of a design file not yet on the default branch says to run `git fetch origin` first, and a refused retired workflow version names both ways on (#398).
- Under a delegated approval, a brief whose `touches` no longer parses is taken to mark every risk the delegation keeps for a person, so a person is asked; it was read as marking none (`canon-0-62-2-approval-carries`).

## 0.62.2 (2026-12-24)

An approval, once given, holds until its change ends (`canon-0-62-2-approval-carries`).

### Changed

- Correcting an approved brief no longer takes its approval away. `canon evidence add`, `canon evidence add-all`, `canon gate check` and `canon subjects move` go on, and warn with `BRIEF_APPROVAL_STALE` and the sections that changed. `canon status` shows the brief as approved, with what changed, and asks nobody. An evidence or subject record written meanwhile names the change and the sections in `approval_carried`; canon 0.62.0 and 0.62.1 ignore that field.
- A person is asked again only about what they agreed to themselves: when they approved the brief with their own answer, one an agent recorded for them included, and its User flow, its Out of scope or its kind changed. A delegated approval does not replace that answer: `canon briefs approve --delegated` of a brief whose scope changed since is now refused with `SCOPE_UNTOUCHED`, naming what changed. A delegated approval that canon 0.62.1 or earlier already recorded over such a change still stands. A brief with fewer than two known sections is one scope, so any edit of it is asked.
- A delegated approval holds through every edit but one: a risk marked in `touches` afterwards that the delegation keeps for a person (`untouched`). It stays a person's to answer when the policy changes later, and another delegated approval is refused with `SCOPE_UNTOUCHED`.
- When the approved text is in no commit, the approval holds and the warning says so; in a shallow clone it names the command that fetches the history. When git or `canon.yaml` cannot be read, the command refuses as before.

`canon briefs approve` can run again at any time and covers the text as it is then. A plan review, an author record and a chore review still count only for the text they read. Restoring the approved text clears the warning.

## 0.62.1 (2026-12-24)

A command searches the git history of briefs at most once, and later commands only what is new (`canon-0-62-1-history-walk`, #401). If 0.62.0 is slow in a repository with many branches, this release is for you.

### Fixed

- An approval recorded before 0.62 names the digest of the whole brief. When the brief was edited since, 0.62.0 looked up the approved text in the history of every branch, once for each such brief, in every command. One search now answers for all briefs, and what it lists is kept. A later command in any worktree of the clone searches only the commits that came since. A command that needs no old text searches nothing. The answers are those of 0.62.0.
- `canon status`, and the commands that read or act on one change, no longer open the records of past migrations and approvals, and `canon status` no longer opens the archive unless a rule has to judge history (`canon-0-62-2-fewer-reads`, #374). In a repository with a long history these were most of what a command read, so it now uses less memory and time. `canon status` reports unreadable records only among those it reads: damage in an archived or migration record is named by `canon gate check`, and `canon status --json` lists fewer files and so another digest of them.

### Upgrade notes

- The first command in a clone that needs an old text still searches the whole history once. A CI job that starts from a fresh clone does so in every run.
- canon keeps the list in the clone's git directory, in a file whose name starts with `canon-brief-history-`. It is not tracked. You can delete it: the next command searches again.
- Everything the entry of 0.62.0 says about upgrading every checkout and CI of a repository together holds when you come from 0.61 or older.

## 0.62.0 (2026-12-23)

Remote mode works from any worktree (`canon-0-62-remote-any-worktree`, #366), a write opens only what it needs (`canon-0-61-6-own-history`, `canon-0-61-6-code-tree-paths`, #374, #362), a policy can let process checks warn for a limited time (`canon-0-62-advisory-mode`), an approval stands while the brief's contract is unchanged (`canon-0-62-brief-contract-digest`), workflows say who may write a role, check artifacts against a schema and retire an old version (`canon-0-62-role-binding`, `canon-0-62-artifact-schema`, `canon-0-62-workflow-retire`, #349, #332, #335), a design citation can be pinned to a merged commit (`canon-0-62-design-ref-pin`, #331), findings whose source is gone can be settled (`canon-0-62-dangling-findings`, #330), CI outside GitHub Actions gets a token of the canon server (`canon-0-62-ci-peltide-exchange`), and eight small fixes (`canon-0-61-6-small-fixes`).

### Upgrade every checkout and CI of a repository together

An older canon misreads or refuses some of what 0.62 writes:

- It reads an approval or a plan review recorded by 0.62 as stale. A `--digest` printed by an older canon is refused; read the brief again to get the new one. Upgrading rewrites no record: an approval recorded before 0.62 stands while the contract of its brief is unchanged. If the brief was edited outside its contract, canon needs the git history to see that, and a shallow clone reports that the text cannot be recovered.
- It refuses a workflow version that uses `roles`, `separate` or an artifact schema, and every workflow event of a repository after the first `canon workflows retire`.
- It refuses `briefs.require_refs.design[].pin` in `canon.yaml` and `advisory` in the policy.
- It does not read a settlement of a finding and keeps counting its reference as dangling.

In remote mode, upgrade the canon server first. A records repository made before 0.62 lacks the rule that protects every records branch: an administrator adds it as `docs/remote/install.md` shows, and `canon remote check` fails until then.

### Added

- Remote mode: a review, an approval or evidence recorded in any worktree counts for the branch it is about. canon finds the branch by the change and the judged commit, or takes the one you name. Two sessions that write at the same moment both keep their records. `canon status` names other branches with unmerged records.
- `advisory` in the policy, with an end date at most 30 days after the approval and a reason. Until that date a missing step of the process, such as an approval, a review, a workflow step or fresh evidence, is a warning: `canon gate check` exits 0 and lists it, and the write is made and says so in its record. False or unreadable records and acts without the right to them are refused as before. Only `canon policy approve` switches it on. After the date everything blocks again, and a subject shipped under it is asked for what was missing.
- Workflows: `roles` binds a role of a workflow to a canon role, and `separate` names roles that one actor or session may not both hold on one change.
- Workflows: a step can name a JSON Schema for its artifact. An artifact that does not match is refused with the place that fails. The schema is locked with the version.
- `canon workflows retire` stops asking a change for the steps of an older workflow version when it follows a newer one. It takes several changes, shows what it would do first, and needs a reason and a person's answer.
- `canon findings settle` settles findings whose review or change no longer exists. The findings stay as recorded and an open blocker still blocks.
- `delegation:` takes the acts `workflow-retire` and `finding-settle`. A `brief-approve` entry gives neither.
- `pin: default-branch` in `briefs.require_refs.design` asks for `path@commit#anchor` with a commit on the default branch. The check contacts no server and prints the command or the citation that helps.
- The canon server exchanges the signed identity token of an issuer named in its settings for a short-lived token of one records repository.
- `canon gate check` without `--change` or `--diff` names open changes whose workflow steps it did not judge.

### Changed

- An approval and a plan review hold for the brief's contract: its kind and the sections Intent, Desired outcome, User flow, Step detail, Acceptance, Questions and assumptions and Out of scope (for a chore also Category, Invariants and Checks), and any section the repository requires. An edit of the title, the Materials section, the frontmatter other than `kind`, or the one `Source:` line above the first section no longer voids anything. A section canon does not know counts as part of the section above it. A refusal names the sections that changed.
- `canon briefs check` blocks a draft that cites code in a section of the contract. An approved brief is not blocked.
- A write no longer stops on a damaged record of another scenario or finding. `canon gate check` still reports it.
- A blocker of a brief review counts as settled by an older approval only when canon can prove that the change shipped. In a shallow clone it can come back as `open-blocker`, with the command that completes the history.
- In remote mode a command that decides, such as the gate check, a write or an approval, refuses when it cannot reach the server. It no longer decides from an older copy.

### Fixed

- `canon evidence add`, `canon reviews` and `canon findings create` opened every archived record of the kind they write. They open the archived versions of their own record.
- A write computed the tree of the repository's code by reading every tracked file, records included, twice. It reads the code alone, once.
- Of two divergence records with the same run and round, the newer one stays current (#312).
- A delegated approval records the session that approved, and is refused when that session wrote the brief under another name (#320).
- An approval file that this user may not read is answered with the permission to restore, never with a new approval (#353). A ledger folder that cannot be listed is reported with its cause (#358).
- A second verification of a round that already failed says that nothing more is needed (#365).
- A port number that contains 401 or 403 is no longer read as a refused login (#382).

## 0.61.5 (2026-12-23)

A blocker of a brief review is settled by a brief review (`canon-0-61-4-brief-findings`, #369), a review round cap can have a start time (`canon-0-61-4-review-cap-since`, #360), `canon migrate` says only what it checked and wrote (`canon-0-61-4-migrate-truth`, #367, #368), a workflow no change can finish is refused (`canon-0-61-2-cli-guards`, #338, #343), a decision ticket is written `GT-<number>` (`canon-0-61-5-ticket-notation`), and two messages say what is true (`canon-0-61-5-true-messages`, #384).

### Added

- `reviews.since` in the policy gives `reviews.max_rounds` a start time. Rounds recorded before it are never violations; in each change and stage the limit is the larger of the cap and one past the highest round before the start. An older canon refuses the key, so raise the canon a repository pins before you add it.
- `--escalation` and `--relay-ref` take a decision ticket as `GT-<number>`; `gt-<number>` is recorded as `GT-<number>`. Records that hold `guillotine#<number>` read as before. An older canon refuses to read a record whose relayed answer names `GT-<number>`: raise the canon a repository pins before anyone writes the new spelling in it.
- `canon schema` says how each option argument is typed.

### Fixed

- A blocker that a brief review raised, that names no scenario and is closed `fixed`, is settled by a later approving brief review of the text as it stands. Until now only new evidence of every evidenced scenario of the subject settled it. No repository gets a new `open-blocker` report.
- `canon migrate` makes an old review current only after it read the scenario at the reviewed commit. In a clone that lacks the history it refuses before it writes and names the commands that complete the clone. The preview lists every old review it leaves, with the reason.
- The record of a ledger migration lists the files the run left on disk, and no version a later step of the run replaced and no file git ignores.
- `canon workflows check` and `canon workflows lock` refuse a step whose separate branches each hold a step that cannot be skipped. A version already locked in that shape keeps working and is reported as a warning.
- An option typed by its schema name, such as `--workflowRole`, is answered with the option it means.
- A request refused because its idempotency key was used for another request no longer prints the key, and neither does the text answer of a repeated request.
- `canon gate check` names `canon reviews scenario` alone for a scenario without a current review. It also named `canon reviews change` for a chore, which does not count for a scenario.

### If you migrated reviews from before canon 0.15

canon before 0.61.5 could make such a review current without checking it. That happened in a shallow, single-branch or blob-filtered clone, in a folder without git, when the reviewed commit no longer existed, and when that commit did not hold the scenario. To find such reviews:

1. In a full clone, add a worktree at the commit before the one that rewrote the reviews.
2. Run `canon migrate` of 0.61.5 there without `--commit`. An older canon does not list the reviews.
3. Look up each review it lists with `canon query --kind review` in the repository as it is today. Record a new review for each one that still counts.

When there is no such commit, or the preview shows only the move to the record format of canon 0.58 and lists no review, review again every scenario whose review is older than the migration.

## 0.61.4 (2026-12-23)

A command reads each record kind once (`canon-0-61-4-read-once`, #364). In a repository with about 18,000 record files `canon status` took two minutes, nearly all of it canon's own computing; the numbers before and after are in #364.

### Fixed

- `canon status`, and every command that names the next step after a write, read, copied and sorted the same records again for each subject and each change. They now read each record kind once. The answers are the same, apart from the two differences under Changed.
- Each item of a batch (`--input` with a list) worked out the next steps of the whole repository, and the batch threw them away. It no longer does.
- Reading a record kind hashed every record to put them in order. Now only records with the same time and the same name are hashed; the order is the same.

### Changed

- An item of a batch answer no longer carries the `waitingOn` and `nextOmitted` of the repository's next steps. The guide has said since 0.49 that an item holds its report alone. The commands that name fixed steps of their own (`features create`, `scenarios retire`) still give `waitingOn` under a declared role.
- `inputs` of `canon status --json` lists fewer files. The brief of an approved change, or of one whose flow has scenarios, is no longer read when every subject that adopts the change is `specced` or `retired`: its text decides nothing there. It is then not in `inputs.files`, and an edit of it alone does not move `inputs.digest`.

## 0.61.3 (2026-12-23)

Commands that ask about one change no longer open the archive (`canon-0-61-3-archive-on-demand`, #374), and a delegated approver can approve a brief on their own reading (`canon-0-61-3-approver-reading`).

### Added

- `requires: approver-reading` in a `delegation:` entry of the policy. The approver reads the brief and approves it with `canon briefs approve <change> --delegated --note "<their words>"`, with no plan review. When a plan review of the brief says `revise`, or a blocker of one is open, the approval goes through and warns with `BRIEF_APPROVED_OVER_REVIEW`. An actor or a session that wrote the brief is refused, as before. `clean-plan-review` keeps its meaning.
- `requires` in the JSON answers about a delegated approval says what the approval rests on. `reviewId` is present only when that is a plan review.

### Fixed

- Every command checked every archived record before it answered. Now `canon gate check`, `canon status` and `canon artifacts prune` do, and a rule that judges history reads the archived records it judges. `canon gate check` fails on the same damage with the same message, and on one more kind, named under Upgrade notes.
- `canon briefs get` says who approved a brief, and on what, from the approval's record. Before, it read the `Approved:` line of the brief, so a line that was removed or edited hid the delegation or the relay.
- An `AGENTS.md` block that only differs in wording from the one this canon writes is no longer reported as state from before 0.49. `canon status`, `canon gate check` and `canon context` warned with `LEGACY_STATE_FOUND` and put `canon migrate` first after any release that reworded the block. A block that names a removed command is reported as before, and `canon migrate` still refreshes either.
- The 0.61.2 entry names one difference; there is a second. With `core.autocrlf` and `core.safecrlf` both on, git refused to compute the code tree of a clean work tree with LF files. canon now answers.
- The 0.61.2 entry said that the next release reads each ledger record once per command (#364). That is a later release; this one is about the archive.
- `canon roadmap check` and `canon gate check` no longer judge `spec/status.json` unless `canon.yaml` names it in `roadmap.status_path`. Before, a repository with that file was judged on it by default, and every new record made the file stale.

### Upgrade notes

- canon before 0.61.3 treats `requires: approver-reading` as an invalid entry, which gives no authority. Upgrade every host that works in the repository first, then change the policy and approve it with `canon policy approve`.
- A repository that wants the status file judged writes `roadmap: { status_path: spec/status.json }` in `canon.yaml`. A repository that wrote `status_path: null` to turn the check off can leave it.
- A directory of the archive that is a symlink (`.canon/archive/kind=finding`, for one) was skipped without a word. Now `canon gate check` fails on it with `record-malformed` and names the path, as it did for a symlinked record. Replace the link with the directory it points at.

## 0.61.2 (2026-12-22)

Commands that compute the code tree no longer read every file of the repository (`canon-0-61-2-write-cost`, #336, #362).

### Fixed

- canon starts the code tree of the working tree from the state git already caches for each file, so git reads the files that changed and skips the rest. Before, it started from an empty index and git read and hashed every file, more than once in some commands. The tree id is the same as before, except in the case below. The repository's index is only read. When it is missing or does not read, canon computes the tree as before. In a repository with `core.splitIndex` on, canon no longer writes a shared index file into the git directory.
- The 0.61.1 entry said that no command could clear a `stale-evidence` violation on a replaced verify. A new `done`, a `skip` or a failing verify could; verifying again could not.

### Upgrade notes

- One case gives a different code tree id. A conversion rule (a `filter` or a `working-tree-encoding`) kept the size of a file, and the rule was removed after git last recorded the file. `git status` calls the file clean, and canon now names the content git recorded, where it named the unconverted bytes. An edit of the file is seen as before.
- This release removes the time git spends reading files. `canon briefs attribute` and other writes can still take long in a repository with a large ledger, because canon reads the same records several times (#364). That is the next release.

## 0.61.1 (2026-12-22)

`canon gate check` no longer reports a workflow verification that a later one replaced (`canon-0-61-1-reverify-supersedes`, #328, #359).

### Fixed

- After a step is verified again with a pass, `canon gate check` re-checks the artifacts of the passes that settle the step now, the ones `canon workflows status` counts. Under `verify.mode: all` that is each workflow role's latest pass; under any other mode it is the step's latest pass, whichever role recorded it. Before, every passing verify since the step's last `done` was re-checked, so a role that verified again after its artifact changed kept a `stale-evidence` violation that no command could clear. A pass that still counts is reported as before when its artifact changed (`stale-evidence`) or lost a key the step requires (`malformed-evidence`). The checks for self-verification and for shared sessions still read every verify event (#328).

### Upgrade notes

- A ledger whose only violations were `stale-evidence` or `malformed-evidence` on a superseded verify is clean after the upgrade. Nothing needs to be rewritten or recorded again.

## 0.61.0 (2026-12-22)

A review round cap with escalation, inherited workflow steps recorded once, and brief approvals that keep the policy approval (`canon-0-61-review-round-cap`, `canon-0-61-extends-covers-always`, `canon-0-61-policy-approval-keep`, #323, #325, #346).

### Added

- `reviews: { max_rounds: <n> }` in `.canon/policy.yaml` caps the review rounds of each change, per stage: the plan stage counts plan reviews and plan-stage findings together, the code stage counts code-stage findings. With a cap set, `canon reviews brief` and `canon findings create` refuse a round past the cap with `REVIEW_ROUND_CONFLICT` reason `OVER_CAP`, and a round lower than one already recorded in the stage with reason `BACKWARD` (exit 2, field `/round`). `--escalation <ref>` names the human decision that lets an over-cap round through and is stored with its actor; an escalation on a round within the cap, or with no cap, is `ESCALATION_UNNEEDED`, and one that is blank, on more than one line or of an unknown shape is `ESCALATION_SHAPE` (`REVIEW_ARGUMENT_INVALID` or `FINDING_ARGUMENT_INVALID`). A malformed `reviews:` section, or a `policy.yaml` that does not parse, refuses both commands with `CONFIG_INVALID` reason `POLICY`, with no `error.field` (the message names the `reviews` section) (#323, #351).
- A finding stores its `stage` (`plan` or `code`) and, past the cap, its `escalation`; a plan review stores `plan.escalation`. `canon findings close` carries the escalation into the closed version. A finding written before 0.61 has its stage derived from the review it names, archived reviews included (#323).
- The gate check `review-round-cap`, the eleventh failure class: one violation per open change, stage and round past the cap that no escalated record at that round or later covers, subject `<change>#plan.<round>` or `<change>#code.<round>`. A malformed `reviews:` section or a `policy.yaml` that does not parse is one violation, subject `reviews`, and a review or finding record that cannot be read is one violation naming it. Deferred, dropped and shipped changes are not judged. `canon subjects move --to shipped` refuses a subject whose change holds one (`SUBJECT_INVALID`, reason `REVIEW_ROUND_CAP`), and `--override-reason` does not waive it (#323).
- `canon context` shows `policy.reviews`, `canon status` names the escalation step instead of the ship step for a verifying subject with an open `review-round-cap` violation, and the delegation hints show `--escalation` once the next round is past the cap (#323).
- `canon init` writes `reviews: { max_rounds: 3 }` into the starter policy at every level (#323).

### Changed

- A workflow that extends another covers the parent's steps it inherits unchanged. When a change follows both, a step the child settled on its own records (`done` with its verifications passed, or `skipped` where the parent allows the skip) counts as settled for the parent as long as the parent's own records have not touched it. Coverage follows the exact versions the child is composed of; a step the child overrides, removes or adds, a step that receives a hand-off in the parent, and a child whose definition does not resolve cover nothing. `canon workflows status`, `canon gate check`, the ship guard and the write-time order checks read the same coverage: `canon workflows status` shows `coveredBy` and `via <id>@<version>`, and the gate's unsettled-step messages name the descendant a step may be recorded under. The record format does not change (#325).
- The ATIP `--deep` L2 check runs on a fixture repository without a review round cap, so its domain probes can send `round` at the upper bound of its range (#345).
- CI dependencies: the shared `monotide-haus/ci` preset is at v1.3.1 and `taiki-e/install-action` at v2.91.5 (#291, #302).

### Fixed

- `canon briefs approve` keeps an existing approval of the current policy digest. When `.canon/policy.approval.json` already approves the policy as it is now, a direct or relayed brief approval writes only the brief's approval and leaves the policy approval byte for byte, whoever approves the brief. It co-approves the policy as before when the policy has no approval or its approval names another digest. An approval file that does not read refuses the call and writes nothing: `POLICY_APPROVAL_CORRUPT` (not JSON, a schema violation, a missing quote, an unknown format), `POLICY_APPROVAL_DENIED` (the system refuses the read) or `POLICY_APPROVAL_UNAVAILABLE` (a read a repeat may pass), exit 2, with no `error.field` because the file is no part of the call's input (the message names it). The `POLICY_APPROVAL_DENIED` hint starts with giving the user read permission on the file again. The text output says "policy approval recorded too" only when the call wrote it. The dashboard's approve answers the same way (409 for `POLICY_APPROVAL_CORRUPT`) (#346).

### Upgrade notes

- `canon init` now writes `reviews: { max_rounds: 3 }` into a new repository's `.canon/policy.yaml`, so a new repository refuses a fourth plan or code round of a change unless `--escalation` names the decision that allowed it.
- Existing repositories get no cap: 0.61.0 does not change their `policy.yaml`, and `canon migrate` does not add the key. To turn the cap on, add a `reviews:` section and approve the changed policy again (`canon policy approve`). The gate then judges open changes only: a change that already holds rounds past the cap fails `review-round-cap` until one escalated record at the highest such round or later covers them.
- Changes that recorded the steps a child workflow inherits under both the child and the parent need nothing: the parent's own records still decide every step they touched.

## 0.60.1 (2026-12-20)

`canon migrate` fixes found while moving repositories to 0.60 (`canon-0-60-1-migrate-fixes`, #318).

### Fixed

- A repository that needs both earlier-format steps and the 0.58b ledger stage now learns from the first preview that the migration takes two runs. The preview and the commit report say that a second `canon migrate` follows, and a committed run returns `meta.next` = `canon migrate`, in local and remote mode. A refused or stopped run does not say this (#314).
- The two `preservation_event` records of the ledger stage (`fixity check`, `migration`) carry the time the stage ran. Before, their `at` was made up from the plan digest (2026-01-01 plus an offset). A resumed run keeps the time of the run that planned it. Idempotency keys still derive from the plan digest (#316).
- The `canon.yaml` skills comment is rewritten whole or not at all. A comment with one line edited by hand is left byte for byte, instead of being half-rewritten with "follow this list" twice (#317).

### Upgrade notes

- Repositories that 0.60.0 already migrated keep the made-up `at` on their two migration events. canon does not rewrite records it wrote, so 0.60.1 leaves them.
- A `canon.yaml` whose skills comment an earlier `canon migrate` half-rewrote has "follow this list" twice. 0.60.1 does not repair it, because the comment no longer matches any released spelling. Replace the two lines by hand with the comment `canon init` writes now.

## 0.60.0 (2026-12-20)

Roadmap and status freshness gates, ledger-drift validation, and strict spec coverage/dangling-reference policy gates (`canon-0-60-roadmap-gates`, #310).

### Added

- `roadmap:` section in `canon.yaml` (`path`, `status_path`, `max_status_age_hours`, `status_self_files`, `require_present`) and `canon roadmap check` validating `spec/roadmap.json` v2 (forbidding manual `status` fields, verifying acyclic `dependsOn`, and checking `links.canon` / `links.changes` against the ledger) with canonical repo-root path containment (#310).
- `spec/status.json` v3 validation with three-condition freshness (`HEAD` match, `status_self_files`-only commits since `status.commit`, and squash-merge freshness when `HEAD` modifies `status_path` within `[headCommittedAt - max_status_age_hours, +5m]`) plus six-field ledger-drift detection (`ROADMAP_STATUS_STALE`, `ROADMAP_STATUS_DRIFT`, `ROADMAP_INVALID_PATH`), integrated into `canon gate check` (`stale-evidence`, `malformed-evidence`, `uncovered-cell`) and `canon status` (#310).
- Policy rules `spec_coverage.disallow_unowned` (requiring every non-excluded scenario to declare an owning `subject_id`, reported as `uncovered-cell`) and `spec_coverage.disallow_dangling_references` (blocking unresolved committed ledger references in `canon gate check`) (#310).
- Dogfooded repository roadmap and status artifacts (`spec/roadmap.json`, `scripts/gen_status.py`, `spec/status.json`) wired into `canon.yaml` (#310).

## 0.59.0 (2026-12-19)

Record-format cutover and crash-safe migration (`0.58b`), authoritative `change_state` brief approvals, Ed25519 DSSE approval envelopes, PREMIS `preservation_event` audit trails, scenario retire/supersede lifecycle, test-target and review-session gates, and path-triggered workflow/diff gates (`canon-0-58b-migrate-dsse`, `canon-0-59-workflow-gates`, #301, #304, #305, #306, #307, #308).

### Breaking

- **Format marker and admission gate:** New repositories initialized with `canon init` write `.canon/format` (`0.58`). Repositories with pre-0.58b records, legacy `approval-relay.json` files, or legacy `Approved:` lines without matching `change_state` records must run `canon migrate --commit` before other commands proceed (refused with `MIGRATION_REQUIRED`, exit 2); repositories with an incomplete migration journal refuse with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`) until `canon migrate --commit` resumes or `canon migrate --abort` rolls back.
- **Brief approvals moved to `change_state`:** `canon briefs approve` now writes an authoritative `change_state` (`state: "approved"`) record chained with `supersedes` (schema 3) and updates the `Approved:` line in `brief.md` strictly as a display projection. `approval-relay.json` is retired; hand-editing an `Approved:` line without a backing `change_state` record no longer counts as approved.
- **Ed25519 DSSE replaces SSH signatures:** Risk approvals (`canon evidence approval-payload` / `canon evidence add`) and strategy promotion/rollback approvals (`canon strategies approval-payload` / `promote` / `rollback`) now emit and verify DSSE 1.0.2 PAE Ed25519 signatures in process against the JSON signer list (`allowed-signers.schema.json`) instead of shelling out to `ssh-keygen`. Retired `-----BEGIN SSH SIGNATURE-----` signatures fail closed with `SSH_SIGNATURE_RETIRED`.
- **Legacy migration command surface:** `canon migrate` upgrades pre-0.58b ledger, archive, and SQLite `progress.db` records, rewrites transitive `pointer`, `checks`, and `supersedes` references, folds legacy `Approved:` lines and `approval-relay.json` into `change_state` records, retires SSH signatures into `.canon/history/0.57/` (or gitignored `.canon/learn/history/0.57/` for local-only files), and supports crash-safe resume (`--commit`), `--abort`, `--prune-backup`, and `--restore-progress`.

### Added

- `preservation_event` candidate record kind (`kind=preservation_event`, PREMIS 3.0 event types: `policy assignment` (`poa`), `digital signature validation` (`dig`), `migration` (`mig`), `fixity check` (`fix`)) written during migration, policy approval, signed risk approval, and strategy promotion/rollback, and published in `crates/canon-model/schemas/kinds.json` and `canon context` (#301). Repositories that ignore `.canon/ledger/*` with per-kind re-includes must add `!.canon/ledger/kind=preservation_event/` (handled automatically by `canon migrate`).
- Unified `PLAN_LOCK` and `op_journal` crash-safe multi-step writes for `canon briefs approve`, `canon policy approve`, `canon evidence add`, `canon strategies promote`/`rollback`, and `canon migrate`, plus CAS publish coordination on remote ledgers (#301).
- ATIP-0043 idempotency-key store and lazy `SchemaRegistry` initialization (#304, #305).
- External report paths for `canon evidence add`, `fixed_at` SHA reclose validation, independent review session guard, and `finding-id-conflict` gate checks (#306).
- Scenario lifecycle retire and supersede commands (`canon scenarios retire`, `canon scenarios supersede`) with test-target existence gating (#307).
- Path-based `workflows.triggers` in `canon.yaml` (`id`, `paths`, `exclude_paths`, `require_workflows`, `waive_roles`) and `canon workflows waive` (recording `WorkflowEventKind::Skip` with `waived_trigger`), enforcing `steps: all` evaluation whenever a trigger fires and rejecting `quick+skip` on `skippable: false` steps (#308).
- Multi-verifier `verify.mode: any | all` in `workflow/1` definitions requiring independent sessions from every listed role with write-time and gate-time `WORKFLOW_VERIFY_SESSION_COLLISION` enforcement (failing closed on missing session IDs) (#308).
- `evidence.kind: artifact` with `requiredKeys` validation, `verify.evidence` / `canon workflows verify --evidence`, and canonical repo-root SHA-256 `evidence_digest` pinning re-checked by `canon gate check` (#308).
- `canon gate check --diff <REF>` and `--change <CHANGE_ID>` for PR-scoped diff trigger evaluation and active-change completion checks, plus `briefs.require_refs.conditional` (`when_touches`, `design`, `required_sections`) (#308).

## 0.58.0 (2026-12-18)

Record envelope digests and authority, decision provenance quotes, verification vs. validation evidence split, kind registry and stability checks, JSON Pointer locations, and workflow completion/ledger-integrity enforcement (`canon-0-58-format`, #262, #296, #298, #299). Follow-up 0.59 (`canon-0-58b-migrate-dsse`) adds record-format migration for older generations, `preservation_event` records, approval records replacing `Approved:` lines, and Ed25519 DSSE signatures.

### Breaking

- CLI flags: `--verdict` on `canon evidence add` and `canon evidence add-all` is replaced by `--verification` and `--validation` (`--verdict` is refused as `INPUT_INVALID`); `--relay-ref` (`session:<id>#<turn>`, `<scheme>:<id>`, or `https://` URL) and non-blank quoted words are required with `--relayed-via` on all seven relayed commands (`briefs approve`, `policy approve`, `changes defer`, `changes drop`, `changes reopen`, `divergences accept`, `migrate --commit`); `canon findings create` adds `--pointer <record path>#<json pointer>` and resolves ranged `--file-ref path:L` / `path:start-end` against the bound reviewed revision, refusing missing files or out-of-bounds ranges with `INPUT_INVALID` reason `FILE_REF_UNREADABLE` (plain paths without line numbers are unchanged).
- `--input` JSON keys: `verdict` is replaced by `verification` and `validation` on evidence inputs; `pointer` is added on finding inputs; `relayRef` is required on relayed decision inputs.
- Records: closed-kind records written by 0.58a bump their schema generation and require `digest` (`sha256:` over RFC 8785 JCS without `digest`), `authority`, and `activity` (on work-record kinds); evidence records carry `verification` or `validation` instead of `verdict`; review and acceptance `checks` pins carry `verification` or `validation`; findings carry optional `file_quote` and `pointer`; older-generation records remain readable as written without rewriting, while unknown generations, hybrid fields, missing digests, or missing quotes fail closed as `RECORD_CORRUPT` (`UNKNOWN_GENERATION`, `HYBRID_FIELDS`, `DIGEST_MISSING`, `QUOTE_MISSING`) and `canon gate check` reports `record-malformed` / `record-digest-mismatch`.
- Files: `approval-relay.json` and `.canon/policy.approval.json` move to format 2 (`on_behalf_of`, `quoted_from`, `meaning`, `authority`); new `Approved:` lines in `brief.md` carry `(approval)` after the timestamp (outside the approval digest); `crates/canon-model/schemas/kinds.json` publishes the kind registry with lifecycle states, schema digests, and decision references. Broken `approval-relay.json` files refuse `canon briefs approve` with `RECORD_CORRUPT` (replacing `APPROVAL_RELAY_CORRUPT`).
- Output: `canon status` bumps `statusVersion` from `4` to `5` and adds per-subject `validated` counts; `error.field` on refusals and `meta.warnings` uses RFC 6901 JSON Pointers (`/camelCase`, `/2/session`, `~0`/`~1` escaped) instead of flag spellings.

### Added

- RFC 8785 (JCS) self-describing `digest` sealed via `seal_record` on every closed-kind write across ledger, archive, `_staging`, and git-tier unarchived routes, plus optional JCS `digest` verification on namespaced overlay records.
- Format-2 relayed decision provenance (`on_behalf_of`, `quoted_from`) with entry-first atomic crash recovery for `approval-relay.json` and `brief.md`, conflict detection (`APPROVAL_PROVENANCE_CONFLICT`), and `(approval)` display markers.
- Separate `verification` and `validation` judgments on evidence and divergence acceptances, plus ALCOA+ `Original`, `Complete`, and `Consistent` (`evidence-inconsistent` advisory) summaries in `canon gate check`.
- W3C Web Annotation `TextQuoteSelector` (`file_quote`) on ranged `--file-ref` citations and RFC 6901 `--pointer` references on findings resolved by target `digest` across ledger and archive.
- Generated kind registry `crates/canon-model/schemas/kinds.json` with bidirectional structural stability checks against release tags.

### Fixed

- `canon gate check` now always validates workflow definitions and `.canon/workflows.lock` whenever `workflows.root` is configured (even with zero workflow records), verifies `workflow_event` ledger integrity (rejecting duplicate sequence numbers, unapproved skips of non-skippable steps, self-verifications, and missing required evidence), and fails when any active change of a `shipped` subject following a workflow has an incomplete (`pending`, `awaiting verification`, or `reopened`) step or missing scale judgement (#299).
- `canon subjects move --to shipped` (and `canon status`'s shipped-subject gap check) now unconditionally enforce workflow definition/lock integrity, scale judgement (`WORKFLOW_SCALE_REQUIRED`), required workflow progress (`WORKFLOW_REQUIRED`), and full step settlement on `verifying → shipped` as unwaivable blocking violations (`--override-reason` cannot waive them) (#299).

## 0.57.0 (2026-12-17)

Workflows, committed JSON Schemas for the files you write, delegated approvals bound to a digest, and the npm packages under the `@monotide` scope (`canon-0-58-workflow-step`, `canon-0-57-artifact-schemas`, `canon-0-57-fixes`, `canon-monotide-scope`, `canon-ci-pr-under-2min`, `canon-toolchain-unify`, #275, #259, #261, #260, #265, #271).

### Breaking

- The npm packages moved from the `@journeykit` scope to `@monotide`: `@monotide/canon` and `@monotide/canon-core-darwin-arm64`, `-linux-arm64`, `-linux-x64` and `-win32-x64`. Install `@monotide/canon` and drop `@journeykit/canon`; 0.57.0 is not published under the old name (#260).
- `canon.yaml` is checked against its schema at the entry of every command: a key or value that breaks it is `CONFIG_INVALID` with the section's reason and the location. A `policy.yaml` that breaks its schema is `POLICY_INVALID` for `canon policy approve` and `canon briefs approve`. An `approval-relay.json` that is not JSON or breaks its schema is `APPROVAL_RELAY_CORRUPT` for `canon briefs approve` (#259).
- `canon briefs approve --delegated --digest <change>=sha256:<digest>` refuses a digest that is not the brief's now with `RELAY_DIGEST_STALE` and writes nothing; a digest for a change the call does not approve, or a missing one for an approved change, is `INPUT_INVALID` (#261).

### Added

- Committed JSON Schemas for the brief frontmatter, `canon.yaml`, `policy.yaml`, `policy.approval.json` and `approval-relay.json` (`crates/canon-model/schemas/{brief,canon-yaml,policy-yaml,policy-approval,approval-relay}.schema.json`), generated from the types in `canon-model::files` and checked for drift. `canon init-check` has a `schema` section, `canon status` warns `APPROVAL_RELAY_UNREADABLE` for an unreadable relay file, and a `policy.approval.json` that breaks its schema reads as unreadable (#259).
- `workflow/1` and `scale/1`: the formats of a repository's workflow definitions (`<workflows.root>/<id>/<version>.yaml`) and scale levels, published as `crates/canon-model/schemas/workflow.schema.json` and `scale.schema.json`, by `canon schema workflow --json` and `canon schema scale --json`, and in the `canon-workflows` skills page.
- `canon.yaml` `workflows:` (`root`, `required`, `patterns`, `scale`), validated by the canon.yaml schema.
- `canon workflows check` (a verdict: `WORKFLOW_CHECK_FAILED`, exit 1, one problem per line with its file and JSON Pointer), `canon workflows lock` (appends to `.canon/workflows.lock`; a version with no line is `WORKFLOW_LOCK_REQUIRED`, an edited one `WORKFLOW_LOCK_CONFLICT`), `canon workflows show [--effective]` and `canon workflows status <change>`.
- The record kind `workflow_event`, written by `canon workflows done|skip|judge|verify`: order (`WORKFLOW_STEP_CONFLICT`), revise loops that reopen later steps, skips with a rationale, evidence checked by kind or by a `workflows.patterns` regular expression, scale judgements, workflow roles with independent verification, and handoffs between workflows (`--from <event-id>`).
- `--workflow <id>@<version>` and `--step <id>` on `canon evidence add` (and its batch and `add-all`), `canon reviews brief|scenario|change` and `canon findings create|close`, and `workflow:`/`step:` in a brief's frontmatter. With `workflows.required: true` a record without them is refused with `WORKFLOW_REQUIRED`.
- `canon gate check` fails when a record names a workflow version missing from the lock or from the tree, and when two events of one change share a sequence number. `canon status` and `canon subjects get` print where each change stands in its workflows.

### Fixed

- `canon reviews brief` records the reviewer's session, resolved from `--session`, `CANON_SESSION` or the harness variable, and a plan review from the author's session is `SELF_REVIEW` (#261).
- Two findings under one `<change>_<round>_<seq>` stay two findings. `canon findings create` refuses a taken change, round and seq with `FINDING_EXISTS` naming the next free seq, and `canon findings close` refuses an id that names two findings (`FINDING_CONFLICT`, reason `AMBIGUOUS`) or a still-staged one (`STAGED`). The gate's finding fold, `canon findings list`, the archive's supersession and the delegated approval's open-blocker check all key by the finding's identity (#261).

### Changed

- Pull request CI finishes under two minutes: it selects the affected crates and the scoped JS and ATIP jobs, shards the offline tests with nextest, and skips native release builds except on `release/*` branches. The full suite and the ATIP `--deep` L2 check still run on `main`, and `publish.yml` waits for that L2 pass (#265, #274).
- Bun 1.4.5 and TypeScript 7.1.1-rc across the workspace; the platformer example runs on `bun test` (#271). Dependencies are pinned (#253, #254, #256).

## 0.56.0 (2026-12-16)

Evidence says where it ran, a brief cites its design, and nobody approves a brief they wrote (`canon-0-56-live-proof`, `canon-0-56-brief-design-refs`, `canon-0-56-self-approval`, #246, #242).

### Breaking

- `canon changes create` and `canon briefs attribute` require `--actor` and a session, and `canon briefs approve --delegated` requires a session. Without one the command exits 2 with `INPUT_INVALID`.
- The session defaults from the harness: `PI_SESSION_ID`, `CLAUDE_SESSION_ID` or `ANTIGRAVITY_CONVERSATION_ID`, the first one that is set. An explicit `--session` or `CANON_SESSION` that differs from it is `INPUT_INVALID`.
- A change that is still open needs `canon briefs attribute <slug> --actor <id>` before its next delegated approval: a brief created before 0.56 has no author record, so `canon briefs approve --delegated` refuses it with `UNATTRIBUTED`.

### Added

- `@proof:package`, `@proof:stack` and `@proof:live` tags on a scenario say how far its evidence has to reach. `canon scenarios create --proof <level>` writes the tag, and `canon evidence add` and `canon evidence add-all` take `--proof <level>` and `--environment <text>`; `live` needs `--environment` (one non-blank line naming where it ran), and `canon evidence add-all --from-ci` records `package` unless told otherwise. `canon status` and `canon subjects get` count a subject's `@proof:live` scenarios that wait for live evidence.
- `spec_coverage.require_proof` in `.canon/policy.yaml` (`scope`, and `mode: require | warn`) makes the gate hold each tagged scenario to its level. A `@proof:live` scenario with no live evidence is the uncovered cell `live_proof_missing`, a `@proof:stack` scenario with no stack or live evidence is `stack_proof_missing`, and a tag outside `package|stack|live` is `proof_tag_invalid`. With `mode: warn` the same findings are `proof_missing` advisories. `--override-reason` does not waive them.
- `briefs.require_refs` in `canon.yaml` holds a feature brief to its design: a link to the design anchor (`design`), the module's place in the modules map (`modules`) and the imports it depends on (`imports`). `canon briefs check` reports `brief.design-ref`, `brief.module-place` and `brief.imports`; they block `canon briefs approve`. A brief that is already approved and unedited never blocks: a missing citation is skipped, and a cited anchor, file or module that has since disappeared is an advisory. Editing the brief turns every blocker back on. A brief may have a `## Materials` section, and the frontmatter keys `modules` and `imports`.
- `.canon/changes/<slug>/authors.jsonl` records who wrote the brief. `canon changes create` writes the first record, and the new `canon briefs attribute <slug> --actor <id>` adds one for the brief as it is now.
- A delegated approval (`canon briefs approve --delegated`) is refused, in this order, with `UNATTRIBUTED` (no author record carries the brief's current digest, or a line of `authors.jsonl` does not parse), `SELF_APPROVAL` (the approving actor or session wrote the brief), `NO_REVIEW`, `REVIEW_REVISE`, `SAME_ACTOR`, `SELF_REVIEW` (the latest plan review is by an author of the brief) and `OPEN_BLOCKER`. `canon briefs get` and `canon status` show `SELF_REVIEW` too.

## 0.55.0 (2026-12-15)

Briefs can be written in Japanese (`canon-0-55-japanese`, #240).

### Added

- `language: ja` (and `canon init --language ja`) ships Japanese section guidance: `canon briefs check`, `canon briefs get` and the brief-shape skill show it under the English headings. A brief whose text is Japanese is judged by Japanese prose rules whether `language:` says so or kana in the text does.
- Japanese prose rules reuse the existing rule ids (evaluative phrases, opening connectives, contrast, degree words, AI vocabulary, decision history, parentheticals, sentence, section and total length, paragraph length, key sentence, code citation). Two rules are Japanese only: `prose.ja-ending` reports the sentences of the smaller style in a section that mixes the plain style (`だ`, `である`, a verb's plain form) with the polite style (`です`, `ます`), and `prose.ja-wording` reports weak phrases (`かもしれない`, `と思われる`) and redundant phrases (`することができる`). Both are advisories.
- `。`, `！` and `？` end a sentence whatever follows, so Japanese sentences written without a space are counted one by one. A Japanese sentence's limit is 100 characters; section and total budgets for `ja` use the `ko` numbers.
- `なし`, `特になし` and `該当なし` are none answers, and a decision note recognises `2026年12月15日`, `12月15日` and `2026年12月`.

### Changed

- A Chinese-script brief (`zh`) still gets the structure rules and no prose rules; `ja` is no longer in that group.

## 0.54.0 (2026-12-15)

- The repository moved to `monotide-haus/canon`, and the server image and the Helm chart are now published to `ghcr.io/monotide-haus/canon-server` and `oci://ghcr.io/monotide-haus/charts/canon-remote`

OpenSpec support ends (`canon-0-54-openspec-end`, #183, #178). Nobody used the `openspec` plan dialect any more, and a default that was never asked for had survived three requests to remove it.

### Breaking

- The `openspec` plan dialect and the `openspec-task` artifact adapter are gone. A `plans.sources` entry that names `openspec` is refused by every command that reads the plan sources: `canon tasks done`, `canon runs create --task`, `canon evidence add --task` and `canon ingest-plans` exit 2 with `CONFIG_INVALID`, reason `PLANS`, `refused: true`, `error.expected` `[superpowers]` and neither `field` nor `received`; `canon init-check` fails its `plans` section (exit 1, `CONFIG_CHECK_FAILED`); `canon status` and `canon search` exit 0 with the warning `REFERENCES_UNCHECKED`; `canon query` exits 0 with `data.dangling.unchecked`. `canon ingest-plans --dialect openspec` is `INPUT_INVALID` (reason `INVALID_VALUE`, field `/dialect`, exit 2). Remove the entry from `plans.sources` and keep the `openspec/` directory as history: canon reads nothing under it.
- A key `artifacts.openspec_root` in `canon.yaml` is refused by `canon ingest-records` (`CONFIG_INVALID`, reason `ARTIFACTS`, exit 2) instead of being read as absent; remove it.
- `canon tasks done` flips a task of canon's own `.canon/changes/<change>/tasks.md` only. A `superpowers` plan document locates a task but never flipped one.
- `canon migrate` no longer moves the changes `canon change new` wrote under `openspec/changes/` to `.canon/changes/`, copies no `Approved:` line of an external `proposal.md` into a pointer brief, and reads no `plans:` section (so it no longer refuses a repository for an entry it cannot read). A repository that has not run `canon migrate` since 0.16 migrates with 0.53 first.
- A change with no canon `brief.md` no longer has an external `proposal.md` looked up for it: it reads as `briefExists: false`, with no `source` and not enforced. `canon status` no longer warns `CONFIG_UNREADABLE` for an unreadable `plans:` section (that warning had no other producer and is gone from the warning registry); the `REFERENCES_UNCHECKED` warning stays.
- `canon init` writes no commented `openspec` example in `plans:`, and the sentence "which canon only reads: it never writes into them, except that `canon tasks done` flips a task's checkbox in their tasks.md" is one line, "which canon only reads and never writes into."

### Added

- `staleness: { mode: off | warn | require }` in `.canon/policy.yaml` (`canon-staleness-off`). The commit-based staleness check (a changed path that matches the record's surface, or HEAD more than `staleness.max_commits_behind` commits past it) can be turned off. `off`: `canon gate check` reports no `stale-evidence` from commits, the check starts no git process, and `canon status` asks git nothing for staleness and prints no `STALENESS_UNRESOLVABLE`. `warn`: the check runs and each cell it would degrade is an item of one `stale_evidence` advisory (the first 20 items; `advisories[]` of `--json`), the exit status as if the cells were green. `require` is the behaviour of 0.54 and the default when `mode` is absent. A `mode` other than those three, or an unknown key under `staleness:`, is an `uncovered-cell` violation naming the allowed values or keys, and the check keeps running. The risk-tier approval check judges approvals against commits in every mode, and `stale-evidence` that is not about commits (a bound file whose bytes are gone, `spec_coverage.require_ci_run`) stays on. `canon context` shows `mode` beside `max_commits_behind` and `surface_scoped` (text, and `policy.staleness.mode` in `--json`). Setting the mode is a policy edit, so `canon policy approve` as for any other. Remote mode, `canon migrate` and the risk-tier check still read history, so a shallow CI checkout is enough only when none of them is in use.

### Changed

- `canon migrate` takes the two example lines and the sentence above out of the `canon.yaml` an earlier `canon init` wrote (0.17.0 to 0.53.0), each only when its bytes are exactly what that release wrote, and its preview names a line it removes with its number and no new line. The scaffold table may now take lines away.
- `canon-ingest`'s change-directory engine moved out of the adapter into `plan_adapters/change_dir.rs`; canon's own plan source uses it as before.
- The error code `CONFIG_INVALID` has two new reasons, `PLANS` and `ARTIFACTS`.

### Removed spellings (0.54)

<!-- canon:generated removed-054 begin -->
| 0.53.0 spelling | 0.54.0 spelling | What changed |
|---|---|---|
| the value `openspec` of `canon ingest-plans --dialect` and `plans.sources[].dialect` in canon.yaml | none | keep the directory as history and remove the source |
<!-- canon:generated removed-054 end -->

### Upgrading

Remove every `plans.sources` entry that names `openspec` (and `artifacts.openspec_root`), keep the directory, and run `canon migrate` to take the scaffold lines out of `canon.yaml`. A script that passed `--dialect openspec` to `canon ingest-plans` uses a `superpowers` plan document, or canon's own `.canon/changes/`.; the old `ghcr.io/journeyworker` addresses keep the versions pushed there so far.

## 0.53.0 (2026-12-10)

A delegation entry can be limited to the briefs it is meant for, the `skills:` comment in `canon.yaml` names all three commands, and a JUnit test now catches a double decode (`canon-0-53`). Nothing that worked in 0.52.1 changes.

### Added

- The `delegation:` entries of `.canon/policy.yaml` take three optional keys: `kinds` (`feature`, `chore`), `untouched` (any of `deletion`, `contact`, `hands`, `money`) and `when: {cel: "<expression>"}`, canon-policy's closed CEL dialect over the brief's latest `Change` record (read `record.change_id` and `record.subject_ids` only: the other fields hold the text of the day the change was imported). The keys are AND; a wrong value makes the entry invalid (`DELEGATION_INVALID`, no authority). An entry without them reads, and writes its `Approved:` line, as in 0.52.1.
- The brief frontmatter key `touches`, a list of `deletion`, `contact`, `hands`, `money`. `touches: []` declares none of the four, no key declares nothing, and a value outside the four is a `brief.frontmatter-invalid` blocker. Under an entry with `untouched`, a brief with no `touches` is outside the scope (`SCOPE_UNDECLARED`), so declaring it changes the brief and needs a new plan review. canon cannot verify the declaration: the independent plan reviewer compares it with the brief (`canon skills get role-planner`, `role-reviewer`).
- `DELEGATION_REQUIRED` has four new reasons, `SCOPE_KINDS`, `SCOPE_UNDECLARED`, `SCOPE_UNTOUCHED` and `SCOPE_WHEN` (exit 2, `refused: true`, no `error.field`, nothing written). They are read after `NO_GRANT` and before `POLICY_UNAPPROVED`, in that order. `canon briefs get` (`data.delegation[].unmet`) and `canon status` judge each entry on its own scope: a brief outside an entry gets no delegated step from it, and the human's approval stays.
- The commented `delegation:` example of a new starter policy lists the three keys.

### Changed

- `canon init` writes "`canon skills-install`, `canon skills-check` and `canon skills-doctor`" in the `skills:` comment of `canon.yaml` instead of `canon skills-install|check|doctor` (#195); `canon skills-install --harness` writes the same comment. `canon migrate` brings the 0.17.0 to 0.52.1 spellings of both lines up to date.

### Upgrading

Changing a scope is changing the policy: run `canon policy approve` again (a human), because the policy digest changes; `canon briefs approve` holds a changed `delegation:` back (`policyHeld`). `touches` is read by 0.53 and later only: 0.52.1 and earlier refuse it as an unknown frontmatter key. An approved policy that already holds `kinds`, `untouched` or `when` in an entry was read by 0.52.1 as an invalid entry (`DELEGATION_INVALID`); 0.53 reads the same bytes as a valid, scoped entry, and the policy digest is unchanged, so no new approval is asked for before the scope is on. Check such an entry before you upgrade. In this repository run `canon migrate` after the 0.53 release to bring the `canon.yaml` comment lines up to date.

## 0.52.2 (2026-12-09)

A fix for the canon server's readiness under Forgejo's `REQUIRE_SIGNIN_VIEW`, which canon's chart and compose file set (`canon-0-52-2-server-ready`, INC-1634). No CLI command, report, schema or stored file changes.

### Fixed

- `server.get` (`GET /v1/server`) answers 200 with Forgejo's version when Forgejo requires sign-in to view. 0.52.1 asked Forgejo for its version without a credential, Forgejo answered 403, and the server stayed at 503 `UPSTREAM_UNAVAILABLE`. The server now asks with its admin token, so before `prepare` has written the token `server.get` is 503 `UPSTREAM_UNAVAILABLE` naming the missing token file, and the server's code has no anonymous call to Forgejo.
- The chart's readiness probe is `GET /v1/openapi.json` instead of `GET /v1/server`. With `server.get` needing the admin token, a probe on it would never pass on a fresh install: `prepare` is a post-install hook, which Helm runs only after `--wait` has seen the pod ready (Flux and Argo CD health gates alike). `/v1/openapi.json` is an open discovery route that serves no records and no Forgejo data and needs no credential. A fresh install now reports the pod ready as soon as the server listens, before `prepare`; `GET /v1/server` is what tells that Forgejo and the admin token work. A deployment that runs `prepare` before the server (an Argo CD Sync hook in an earlier wave) is ready at once, and `server.get` answers 200.
- Because the probe no longer follows Forgejo or the admin token, an upgrade's new pod becomes ready, and replaces the old one, even when it cannot reach Forgejo or holds a token Forgejo refuses. Check that `GET /v1/server` answers 200 after every install and upgrade (`canon remote check` reads it), and monitor that URL.
- `server.get` is open, so an anonymous caller now reads `forgejoVersion`, the version of the server's own Forgejo, which Forgejo itself hides from anonymous callers under `REQUIRE_SIGNIN_VIEW`. This is accepted: the field is part of the declared `server.get` output.

## 0.52.1 (2026-12-08)

A security patch: no command, report, schema or stored file changes (`canon-0-52-1-security`).

### Security

- quick-xml is 0.42, which reads the JUnit reports of `canon evidence add --report junit:<path>` (RUSTSEC-2026-0194, RUSTSEC-2026-0195).
- rusqlite is 0.43 and its bundled SQLite (libsqlite3-sys) is 0.40, behind the derived search index and the progress store (RUSTSEC-2026-0459).

## 0.52.0 (2026-12-07)

A call starts in a sixth of the work it took in 0.51, refusals no longer repeat what the caller sent, the implicit openspec plan source is gone, `canon skills-install` writes through a provider's linked `skills` directory, and `canon migrate` mends the scaffold comments an older `canon init` wrote (`canon-0-52`, approved in 단두대 #312).

### Breaking

Run `canon migrate` once as a preview in **every repository** after upgrading, before any other command, and commit it with `canon migrate --commit --plan-digest <digest>` when it plans anything. A repository without a `plans:` key that still keeps change material under `openspec/changes/` gets the line `plans.sources: [{dialect: openspec, root: .}]` written into `canon.yaml`; after that canon reads it as 0.51 did.

- Refusals of the input checks no longer carry `error.received` or `details[].received` (ATIP-0006@2.0 1.1, ATIP-0002@3.0): `INPUT_INVALID` (an unknown option, a spare operand, a bad value, a broken rule between arguments, a value a validator refuses: `/id`, `--regime`, `/url`, `/productRev`, `/adopt`), `OPERATION_NOT_FOUND` and `PLAN_STALE`. Read `error.field`, the pointer of the argument, and the request you sent.
- Canon's own refusals that carried a value from the call's arguments, `--input`, the environment or `canon.yaml` no longer carry `received`: `SKILL_NOT_FOUND` (`expected` and `suggestions` stay), `REMOTE_UNAVAILABLE`, `REMOTE_DENIED`, `REMOTE_CREDENTIAL_REQUIRED`, `REMOTE_CREDENTIAL_EXPIRED`, `REMOTE_FORGE_UNSUPPORTED`, `REMOTE_BRANCH_DENIED` (`RESERVED`, `DEFAULT_BRANCH`), `CONFIG_INVALID` (`STORAGE`), and the canon server's `REPOSITORY_NOT_FOUND`, `INPUT_INVALID`, `OWNER_DENIED` and `REPOSITORY_CONFLICT`. `received` stays where it is a constant of canon or a value the server or the install lock states about itself: `STORAGE_MIGRATION_REQUIRED` and `STORAGE_FILE_CONFLICT` (`.canon/hot.db`), `SKILLS_ARGUMENT_INVALID` (the harness name in the install lock), `REMOTE_SERVER_UNSUPPORTED` (the server's status code or surface), and what a batch element or the server itself carries when canon relays its error. The `received:` line of the text-mode refusal goes with it.
- `CURSOR_INVALID`'s `error.hint` is text ("Restart the listing without a cursor.") instead of a step with `operation` and `arguments`. The preview step `PLAN_STALE` offers in `error.hint` and `meta.next` no longer carries `cursor`: the new plan is read from its first page.
- Removed-spelling refusals no longer repeat the caller's values: `error.hint.text` names the replacement spelling (`--harness`, `canon changes create`) instead of the corrected command line, and the hint's step keeps the call's arguments only when the corrected line parses on the replacement command; otherwise it names the operation alone.
- Without a `plans:` key canon reads only `.canon/changes/`; an external plan is read only from a source `plans.sources` names. In a repository that kept `openspec/changes/` without that key, `canon tasks done <n> --parent <change>` refuses with `TASK_NOT_FOUND` (exit 2) and leaves `tasks.md` alone, an external `proposal.md` is no longer found, so the evidence of a subject that adopted such a change is no longer held for its approval, and `canon status` and subject transitions no longer report its brief. `canon migrate` writes the source back as above. Only `canon migrate` still looks at `openspec/` without a source.
- A symlink on the way to a skill projection is refused with the new `SKILLS_TARGET_INVALID` (`refused: true`, exit 2) and its reason `SYMLINK_LEAF`, `SYMLINK_OUTSIDE` or `SYMLINK_UNMANAGED`, before anything is written. In 0.51 `canon skills-install` and the preview of `canon init` refused it as `SKILLS_FAILED` (exit 1); `canon init` after it wrote `canon.yaml` answered `SKILLS_FAILED` (exit 1) and now answers `INIT_INCOMPLETE` with reason `SKILLS_TARGET_INVALID`; `canon migrate` answered `MIGRATION_INVALID` (exit 2).

### Added

- A provider's `skills` directory that is a link, inside the repository, to another selected or unselected provider's `skills` directory (`.claude/skills -> ../.agents/skills`) is written through: `canon skills-install` writes the projection once, under the real path, and `canon skills-check` is clean. The install lock, the `skills-install` report and the `skills-check` report have the optional member `links`, `[{provider, path, target}]`, present only when such a link is there; a lock without links is byte for byte that of 0.51. Both reports' `meta.schemaVersion` minor goes up. When the link is replaced with a directory, the next install writes there and lists the files under the old target in `retained_files`.
- The error code `SKILLS_TARGET_INVALID` with the reasons `SYMLINK_LEAF`, `SYMLINK_OUTSIDE` and `SYMLINK_UNMANAGED`, and the reason `SKILLS_TARGET_INVALID` of `INIT_INCOMPLETE`.
- `canon migrate` plans two more edits of `canon.yaml`: the `plans.sources` entry above, and the scaffold comment lines an older `canon init` wrote, each replaced with the line canon writes now only when its bytes are exactly the old line. The preview names each by line number. Neither runs in remote mode.

### Changed

- A call no longer builds the whole catalog: commands read a structure-only stage, and only `canon schema`, `--fields` and the generated documents build the report schemas; the command tree is kept and parsed in place. `canon status --json` in an empty repository runs 380 million instructions in the dev build (3.26 billion in 0.51.0) and 192 million in the release build, measured with callgrind; the change itself left every output byte for byte as 0.51 wrote it. CI fails a build that passes the limits in `scripts/start-cost.json` (500 million dev, 250 million release).
- The dev profile compiles dependencies at `opt-level = 2`; canon's own crates stay at debug.
- The `atip` crate is 0.8.0 and the checker pinned in `tools/atip-check` is 0.9.0.
- `canon init` writes "`canon changes create` writes brief.md there" in its `plans` comment instead of `canon change new`.
- A refusal of a value clap or a validator judges names the argument and its rule, never the value ("the value given for `--policy` is not one it takes"); `canon schema` states the rule as the argument's domain.

### Fixed

- `canon migrate` in a repository without `openspec/changes/` no longer lists `.canon` and `.git` as openspec material it cannot read.

### Security

- serde_json is 1.0.157 (RUSTSEC-2026-0649 covers 1.0.131 to 1.0.156; 0.51.0 shipped 1.0.150), and the workspace requires at least that version. The other Rust dependencies are at their latest semver-compatible versions.

### Upgrading

Preview and commit `canon migrate` in every repository, as above. A script that read `error.received` reads `error.field` and the request it sent instead, and `error.suggestions` for the close names. A repository in remote mode is not migrated by canon: add `plans.sources: [{dialect: openspec, root: .}]` to `canon.yaml` by hand when it keeps change material under `openspec/changes/` without a `plans:` key, and replace the old scaffold comment lines `canon migrate` lists for a local repository by hand.

## 0.51.0 (2026-12-06)

Remote mode: a product repository's records can live in a records repository on a Forgejo instance instead of in `.canon/` of the product, with the new canon server handing out tokens narrowed to that one repository (`canon-0-51-remote-mode`, approved in 단두대 #257). The progress database is renamed, which breaks every repository until `canon migrate` runs.

### Breaking

Upgrade with `canon migrate` in **every repository and every work folder** (`git worktree` folders too: each has its own progress database). Run it without arguments to preview, then `canon migrate --commit --plan-digest <digest>`. It moves `.canon/hot.db` (its write-ahead log folded in) to `.canon/progress.db` and replaces the one `.gitignore` line `.canon/hot.db*` with `.canon/progress.db*`; `canon migrate-revert` moves it back. Commit the changed `.gitignore` only after every work folder of the repository ran `canon migrate`: a folder still on 0.50 sees its old file as untracked, and 0.50's `init-check` asks for the old line again. Every command that opens the progress database refuses the old name with `STORAGE_MIGRATION_REQUIRED` (exit 2); there is no alias and nothing reads both names.

<!-- canon:generated removed-051 begin -->
| 0.50.0 spelling | 0.51.0 spelling | What changed |
|---|---|---|
| `.canon/hot.db` | `.canon/progress.db` | `canon migrate` moves it in every work folder, and the `.gitignore` line moves with it |
<!-- canon:generated removed-051 end -->

The output names that change with it (each operation's `meta.schemaVersion` major goes up):

- `hotStore` is `progressStore` in the reports of `runs create`, `runs end`, `ingest plans` and `ingest records` (`2.0`).
- `purge`: the `store` value `hot` is `progress` (`2.0`); the report rows' `source_tier` value `hot` is `progress`, and the DuckDB view `stg_hot_records` of `canon report build` is `stg_progress_records`.
- `init-check`: the section `hot-store` is `progress-store`, and its line reads `progress store:` (`2.0`).

A repository in remote mode cannot be opened by canon 0.50 or older (`CONFIG_INVALID`). `AUTHENTICATION_REQUIRED` is now answered: by the canon server, for a credential it does not accept.

### Added

- `canon remote`: `get`, `check`, `login`, `logout`, `exchange`, `sync`, `publish`, `land`, `enable`, `disable` and `archive`. `canon remote enable --url <server>` moves the records to a canon server and leaves the branch `canon/enable-remote`; `canon remote disable` leaves `canon/disable-remote`, which tracks `.canon/` again; `canon remote archive` makes the records repository read-only once that branch is merged. In remote mode every records write is one commit on the records branch named like the product branch, pushed before the command answers (`meta.x-canon.remote`); an `--input` batch is one commit; the default branch's records take only `canon remote land`, which the default branch's CI runs for each merged commit.
- `canon gate check --from-ci [--branch <REF>]`, and in remote mode the checks `remote-tree`, `remote-land` and `remote-land-integrity`.
- `canon status --json`: the optional `data.storage` (`mode`, and the copy of the records in remote mode); `schemaVersion` `1.1`.
- The codes `OWNER_DENIED`, `REMOTE_BRANCH_DENIED`, `REMOTE_BRANCH_REQUIRED`, `REMOTE_COPY_STALE`, `REMOTE_CREDENTIAL_EXPIRED`, `REMOTE_CREDENTIAL_REQUIRED`, `REMOTE_DENIED`, `REMOTE_DRAFT_CONFLICT`, `REMOTE_FORGE_UNSUPPORTED`, `REMOTE_LAYOUT_UNSUPPORTED`, `REMOTE_MERGE_FAILED`, `REMOTE_MODE_CONFLICT`, `REMOTE_MODE_REQUIRED`, `REMOTE_OPERATION_UNSUPPORTED`, `REMOTE_PUSH_FAILED`, `REMOTE_PUSH_INCOMPLETE`, `REMOTE_RECORDS_CONFLICT`, `REMOTE_SERVER_UNSUPPORTED`, `REMOTE_TREE_CONFLICT`, `REMOTE_UNAVAILABLE`, `REMOTE_VERIFY_FAILED`, `REMOTE_WORKTREE_CONFLICT`, `REPOSITORY_CONFLICT`, `REPOSITORY_NOT_FOUND`, `STORAGE_CORRUPT`, `STORAGE_FILE_CONFLICT`, `STORAGE_MIGRATION_REQUIRED`, `STORAGE_UNAVAILABLE` and `UPSTREAM_UNAVAILABLE`, and the warning `REMOTE_STALE`.
- The canon server (`canon-server serve | prepare | check | sweep | backup`), its image `ghcr.io/journeyworker/canon-server:0.51.0` (linux/amd64 and linux/arm64, non-root, with git) and the Helm chart `oci://ghcr.io/journeyworker/charts/canon-remote:0.51.0` (Forgejo 17.0.2), both published by the release, whose run summary names the image digest. `deploy/compose/` builds the server from the checked-out tag, and its file can instead pin the published image by that digest. `docs/remote/install.md` says how to run them; an organization administrator's Forgejo token needs `read:user` besides `write:repository`.

### Upgrading

Run `canon migrate` in every work folder before anything else, as above. Remote mode is off until a repository runs `canon remote enable`; a repository that stays in local mode needs nothing more, and its outputs are byte for byte those of 0.50 apart from the renamed names above.

## 0.50.0 (2026-12-05)

Canon passes `@journeykit/atip-check` 0.7.0 at L2 `--deep`, built on the `atip` crate 0.6.0. One breaking change, ruled by journey in 단두대 #210; everything else is additive.

### Breaking

- A non-object element of an `--input` batch is refused as `INPUT_INVALID`, reason `NOT_OBJECT`, with `error.field` `/<index>` of the element (`--input '[{}, 1]'` answers `/1`). It answered `""` in 0.49. A document that is itself no object (`--input 1`) keeps `""`. A rejected batch still writes nothing.

### Added

- `canon briefs approve --relay-ref <REF>` (with `--relayed-via`) records where the human answered, one word such as `guillotine#169`. The `Approved:` line keeps its shape; the ref is an entry `{digest, ref}` of `approval-relay.json` in the change's directory. The answer's `relay` has `ref`, and a re-approval replaces or drops the entry of its digest. 0.49 never reads the file and shows no ref.
- `canon status --json`: `subjects[].evidence` is `{tests, failures, runAt}` summed over the JUnit reports the subject's latest evidence binds; `subjects[].approval` is `{approvedBy, at, relay?: {tool, ref?}}` of its newest approved brief; `data.inputs` is `{digest, files}` of the files the run read. A report that cannot be read warns `EVIDENCE_ARTIFACT_UNREADABLE`. `--fields` selects each of them.
- A removed command's refusal (`OPERATION_NOT_FOUND`) lists the operation its hint names in `error.expected`.
- The removed-spelling table may mark a spelling with no successor `none` with its reason; the CHANGELOG and CLI pages carry the 0.49 table as a generated block checked byte for byte.
- `publish.yml` moves a `next` dist-tag that ranks below `latest` after a stable release (never in a dry run). `pr-guard.yml` has the job `Required checks`, which passes when `Test` and `Build Native` are green or `Test` is filtered out by its paths.

### Changed

- The `atip` crate is 0.6.0 and the checker pinned in `tools/atip-check` is 0.7.0.

### Upgrading

Nothing to run. A reader of `error.field` for `NOT_OBJECT` in a batch reads `/<index>`; downgrading to 0.49.0 only hides the refs and the `data.inputs` and `subjects[]` members above.

## 0.49.0 (2026-12-04)

### Breaking

Upgrade with `canon migrate`. Run it without arguments to preview, then apply with `canon migrate --commit --plan-digest <digest>`. The apply step backs up changed files under `.canon/migrate-backup/`; use `canon migrate-revert` to preview an undo.

Canon declares **ATIP 2.0 CLI L2**. There are no aliases: removed commands exit 2 with `OPERATION_NOT_FOUND`; removed options are refused with `INPUT_INVALID` and reason `UNKNOWN_ARGUMENT`. Check `error.hint` for the replacement.

- `changes create --id` refuses verbs of the `changes` and `briefs` collections before writing anything.
- Batch output schemas declare only `data.items`; state such as `unchanged` belongs to `meta.x-canon`.
- Unknown and missing argument errors list all of the operation's arguments in `error.expected`.
- `canon schema --json` declares 33 shared arguments once in the tree; operations reference them by name.

#### Command and option changes

<!-- canon:generated removed-049 begin -->
| 0.48.1 spelling | 0.49.0 spelling | What changed |
|---|---|---|
| `canon brief approve` | `canon briefs approve` |  |
| `canon brief check` | `canon briefs check` | the change is the operand, which is required |
| `canon brief show` | `canon briefs get` | the change is the operand, which is required |
| `canon change defer` | `canon changes defer` |  |
| `canon change drop` | `canon changes drop` |  |
| `canon change new` | `canon changes create` | the slug is `--id` |
| `canon change reopen` | `canon changes reopen` |  |
| `canon context-pack add` | `canon context-packs create` |  |
| `canon context-pack show` | `canon context-packs get` |  |
| `canon context-pack verify` | `canon context-packs verify` |  |
| `canon dispatch begin` | `canon runs create` | a dispatch is a run |
| `canon dispatch diff` | `canon runs diff` | a dispatch is a run |
| `canon dispatch end` | `canon runs end` | a dispatch is a run |
| `canon divergence accept` | `canon divergences accept` |  |
| `canon divergence add` | `canon divergences add` |  |
| `canon divergence defer` | `canon divergences defer` |  |
| `canon divergence list` | `canon divergences list` |  |
| `canon divergence resolve` | `canon divergences resolve` |  |
| `canon feature new` | `canon features create` | the surface is `--id` |
| `canon finding add` | `canon findings create` |  |
| `canon finding close` | `canon findings close` | the finding is one operand, `<change>_<round>_<seq>` |
| `canon finding list` | `canon findings list` |  |
| `canon plugin sync` | `canon plugins sync` |  |
| `canon policy show` | `canon policy get` |  |
| `canon prompt add` | `canon prompts create` | name@version is `--id` |
| `canon prompt show` | `canon prompts get` |  |
| `canon review brief` | `canon reviews brief` |  |
| `canon review change` | `canon reviews change` |  |
| `canon review scenario` | `canon reviews scenario` |  |
| `canon scenario new` | `canon scenarios create` | the scenario is `--id` |
| `canon skills show` | `canon skills get` | the guide is the operand, which is required |
| `canon strategy approval-payload` | `canon strategies approval-payload` |  |
| `canon strategy promote` | `canon strategies promote` |  |
| `canon strategy rollback` | `canon strategies rollback` |  |
| `canon subject adopt` | `canon subjects adopt` |  |
| `canon subject move` | `canon subjects move` |  |
| `canon subject new` | `canon subjects create` | the subject is `--id` |
| `canon subject show` | `canon subjects get` |  |
| `canon subject unadopt` | `canon subjects unadopt` |  |
| `canon task done` | `canon tasks done` | `<change>#<n>` is the operand `<n>` and `--parent <change>` |
| `canon adapter authorize` | `canon adapter-authorize` |  |
| `canon adapter validate` | `canon adapter-validate` |  |
| `canon demo init` | `canon demo-init` |  |
| `canon demo review` | `canon demo-review` |  |
| `canon ingest plans` | `canon ingest-plans` |  |
| `canon ingest records` | `canon ingest-records` |  |
| `canon regime show` | `canon regime-show` |  |
| `canon skills check` | `canon skills-check` |  |
| `canon skills doctor` | `canon skills-doctor` |  |
| `canon skills install` | `canon skills-install` |  |
| `--check` on `canon init` | `canon init-check` | a mode that changes what the command does is its own operation |
| `--revert` on `canon migrate` | `canon migrate-revert` | a mode that changes what the command does is its own operation |
| `--all-scenarios` on `canon evidence add` | `canon evidence add-all` | a mode that changes what the command does is its own operation |
| `--from-ci` on `canon evidence add` | `canon evidence add-all` | `--from-ci` records the whole suite, which `evidence add-all` does |
| `--full` on `canon artifacts verify` | `canon artifacts verify` | it always hashes every blob again |
| `--limit` on `canon search`, `canon retrieve` | `--top` | the most hits of one answer, which is never paged |
| `--kind` on `canon search` | `--node-kind` | `--kind` names a record kind |
| `--timeout` on `canon gate install-hooks` | `--hook-timeout` |  |
| `--round` on `canon findings close` | `canon findings close` | the finding is one operand, `<change>_<round>_<seq>` |
| `--seq` on `canon findings close` | `canon findings close` | the finding is one operand, `<change>_<round>_<seq>` |
<!-- canon:generated removed-049 end -->

New in 0.49: `canon skills list`.

#### Successful responses

| Member | 0.48 | 0.49 |
|---|---|---|
| `meta.contract`, `meta.contractVersion` | `atip/1`, `1.6` | `atip/2`, `2.0` |
| Operation | `meta.command`: `evidence add` | `meta.operation`: `evidence.add` |
| `meta.context` | `repo` | Effective `repo` and `as`, when present. |
| `meta.next[]` | `{command, argv, reason}` | `{operation, arguments, reason?}`; callers construct the next invocation. |
| `meta.warnings[].field` | Option name or setting key | JSON Pointer into input only; `DELEGATION_INVALID` and `STORAGE_ROWS_NOT_CARRIED` name the setting in the message. |
| `meta.x-canon` | Extras for reports without room for them | Also carries batch extras. |
| `meta.output` | Name when there are multiple outputs | Same rule; `init-check` declares one output so has no `meta.output`. |
| List `data` | `findings`, `scenarios` | `items` with paging in `meta.page`; other report members remain. The findings and divergences list reports are schema 2.0. |
| Get, list and create items | Some lacked an `id` | A string `id` alongside existing members. Findings use `<change>_<round>_<seq>`, divergence list items use `<project>:<scenario>`, and prompts use `NAME@VERSION`. |
| Guide data | `{name, text, guides, full?}` | `skills.get`: `{id, description, text, full?}`; `skills.list`: `{items: [{id, description}]}`. |

#### Errors and exit status

| Member | 0.48 | 0.49 |
|---|---|---|
| `error.refused` | Absent | Required; `true` for refusal before execution. |
| `error.field` | Option name or pointer | Always a JSON Pointer into the input, including argv arguments (`/round`, `/planDigest`, `/cursor`); `""` points to the entire input. |
| `error.hint` | String | `{text}` or `{operation, arguments?, missing?, text?}`. |
| `error.expected` | Allowed values | Also lists the operation’s arguments for `UNKNOWN_ARGUMENT` and `MISSING_ARGUMENT`, and operation IDs and collection names for `OPERATION_NOT_FOUND` and `OPERATION_REQUIRED`. |
| `error.received` | String | The received JSON value, including numbers, booleans, arrays or objects. |
| Failed call’s `meta.operation` | `meta.command` up to the words resolved | Collection ID for `OPERATION_REQUIRED` if a collection was named; absent for `OPERATION_NOT_FOUND` except an unknown target to `schema`, where it is `schema`. |
| Registry | `exit` | `refused`; eleven negative verdict codes also declare `verdict: true`. |
| Removed codes and reasons | `USAGE`, `UNKNOWN_COMMAND`, `COMMAND_REQUIRED`, `UNKNOWN_KEY`, `FLAG_ONLY_KEY` | `INPUT_INVALID` with reasons, `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`, `UNKNOWN_ARGUMENT`, `CONTROL_IN_DOCUMENT`. |
| Process exit | `0` success, `1` failure after execution, `2` refusal | Unchanged; errors map to `1` for `refused: false` and `2` for `refused: true`. |

- `CONFIG_INVALID` with reason `STORAGE` omits `error.field`; `message` names the `canon.yaml` key.
- `CI_ENV_REQUIRED` omits `field`; `message` lists the missing environment variables.
- `DELEGATION_REQUIRED` omits `field` for `POLICY_UNAPPROVED`, `NO_REVIEW`, `REVIEW_REVISE`, and `OPEN_BLOCKER`. `NO_GRANT` still points to `/as` and `SAME_ACTOR` to `/actor`. Each `OPEN_BLOCKER` detail names its `<change>_<round>_<seq>` finding ID in `message`, not in `field`.
- An `evidence add-all` preflight `PROMOTION_INVALID` refusal names the report record number and scenario in its message and omits `field`.
- `BATCH_INCOMPLETE` is for a stopped `--input` batch item and points to `/<index>`. When `evidence add-all` stops during promotion, it returns `EVIDENCE_INCOMPLETE` with reason `PROMOTION_INVALID`. When `briefs approve` stops midway through several changes, it returns `BRIEF_APPROVAL_INCOMPLETE` with the stopping refusal code as its reason. Both exit 1, omit `field`, keep prior work and put a read step first in `meta.next`.
- `divergences accept` points to `/scenarios` for a scenario outside the index; `findings close` points to `/id` for an invalid finding identity.
- An unselectable `--fields` path is refused as `INPUT_INVALID` at `/fields/<index>` for the offending element. `meta.fields` lists kept paths first, then selected paths in the output’s declared order.

#### Input, batching and previews

- Every operation accepts `--input <JSON|FILE|->`. Use camelCase argument names for both options and positional arguments; the `operands` array is gone. JSON numbers replace numeric strings. `repo`, `as`, and `top` may be in documents; `commit`, `planDigest`, `limit`, `cursor`, `all`, and `fields` are command-line controls.
- An argv integer must match `-?(0|[1-9][0-9]*)`: `+1` and `01` are refused as `INPUT_INVALID` with reason `INVALID_VALUE`. An input document accepts the integer-valued JSON numbers `1.0` and `1e3`, but not `"1"`.
- `{"harness": []}` behaves as if `harness` were absent. Use `{"noHarness": true}` to select no harnesses.
- A batch response has only `items` in `data`. `unchanged`, `waitingOn`, and `nextOmitted` move to `meta.x-canon`; they stay in `data` on single-item responses where applicable. A non-object element is refused with `INPUT_INVALID`, reason `NOT_OBJECT`, and field `""`.
- Input-batch reports are schema 2.1. `BatchItem.error` references `https://atip.chorok.dev/2/error.schema.json`. The `subjects.move` batch schema declares `SubjectMoveReport` for each item payload.
- A partial `evidence add-all` promotion declares `EvidencePromotionPartialReport` in `meta.output` (schema 1.2). The stopped item’s `error` mirrors the outer error.
- Paging help labels the values `--limit <LIMIT>` and `--cursor <CURSOR>`.
- `artifacts prune` previews first. The commit step comes before the next-page step; both the commit step and the preview step in a `PLAN_STALE` error carry the normalized arguments, including `limit`, `cursor`, and `all` when supplied. Paging affects only the preview listing; a commit acts on the whole plan.
- A `migrate` step carries `actor`, `approver`, and `note` only with `relayedVia`.

#### Argument-domain refusals

- A value outside an argument's own domain is refused as `INPUT_INVALID`/`INVALID_VALUE` at the argument's pointer instead of `<code>`:
  - `TASK_ID_INVALID`: `id` of `tasks done` (the form of a task number, now a validator of `id`)
  - `EVIDENCE_ARGUMENT_INVALID`: `--class` of `evidence add`; `--ref` of `evidence add`, `evidence audit`; `--evaluator`, `--evaluator-version`, `--evaluator-digest` of `evidence audit`; `--actor` of `evidence add`, `evidence audit`; `--approver` of `evidence approval-payload`; `--summary` and `--override-reason` of `evidence add`, `evidence audit`
  - `DIVERGENCE_ARGUMENT_INVALID`: `--tracking` of `divergences accept`; `--round` of `divergences add`, `divergences defer`, `divergences resolve`; `--actor` of those three and `divergences accept`; `--approver` of `divergences accept`; `--reason` of `divergences add`, `divergences defer`, `divergences accept`
  - `FINDING_ARGUMENT_INVALID`: `--round`, `--seq`, `--file-ref`, `--summary` of `findings create`; `--actor` of `findings create`, `findings close`
  - `TRACE_OPERAND_INVALID`: `trace` of `trace`
  - `SEARCH_QUERY_REQUIRED`: `text` of `search`
  - `INIT_ARGUMENT_INVALID`: `--language` of `init`
  - `REGIME_KEY_INVALID`: `--role-segment`, `--repo-name`, `--area`, `--hash` of `regime-show`
  - `CHANGE_ARGUMENT_INVALID`: `--ref` and `--reason` of `changes defer`, `changes drop`, `changes reopen`
  - `SUBJECT_ARGUMENT_INVALID`: `--domain` and `--summary` of `subjects create`; `--actor` of `subjects move`, `subjects create`; `--reason` and `--override-reason` of `subjects move`
  - `QUERY_ARGUMENT_INVALID`: `--domain` of `query`
  - `DISPATCH_ARGUMENT_INVALID`: `--actor` of `runs create`
  - `SCAFFOLD_ARGUMENT_INVALID`: `--actor` of `features create`, `scenarios create`
  - `REVIEW_ARGUMENT_INVALID`: `--actor` of `reviews brief`, `reviews change`, `reviews scenario`
  - `STRATEGY_ARGUMENT_INVALID`: `--actor` and `--reason` of `strategies rollback`; `--approver` of `strategies approval-payload`
  - `APPROVAL_INVALID`: `--approver` of `briefs approve`, `policy approve`, `changes defer`, `changes drop`, `changes reopen`
  - `EVIDENCE_APPROVAL_INVALID`: `--approver` of `evidence add`
  - `FINDING_REASON_REQUIRED`: `--reason` of `findings close`
- `TASK_ID_INVALID`, `TRACE_OPERAND_INVALID`, `SEARCH_QUERY_REQUIRED`, `INIT_ARGUMENT_INVALID` and `REGIME_KEY_INVALID` leave the registry: nothing raises them any more. The other thirteen codes above stay for the constraints, validators and conditions that still raise them.

#### What migration changes

- Migration refreshes the managed block in `AGENTS.md` without touching text outside its markers, reinstalls older skill stubs and the install lock, rewrites supported command-word changes in `.claude/settings.json` and `.codex/hooks.json`, and replaces stale managed pre-commit and retrieve scripts.
- Hook lines that need more than a command-word change are listed in the preview and left alone: creates that need `--id`, task and finding identity changes, reads without a now-required ID, and removed options or modes. Migration does not search your workflows, justfiles, unrelated scripts or other tools’ skills. Update JSON consumers yourself.
- Migration previews deletion of retired session and event records, listing affected ledger, archive and staging files and counting rows in `.canon/hot.db` by kind. Only apply deletes them. `canon migrate-revert` restores files and rows from the backup; rows without a backup cannot be restored.
- Before migration, a retrieve hook still calling `canon regime show` exits 0 silently without adding guidance. Dispatch is not blocked. `status`, `gate check`, and `context` warn and put `migrate` first in `meta.next`; they already return the new envelope.

### Changed

- Canon links the crates.io `atip` crate at 0.4.2. CI runs `@journeykit/atip-check` 0.5.3, pinned by `tools/atip-check/bun.lock`.

### Known gaps

- The inherited 0.33 flow `canon-0-33-atip-l0.F8` still has no failure scenario.

## 0.48.1 (2026-12-03)

### Fixed

**A signature the verifier refuses before it reads the payload is refused, not fatal** (`canon-0-48-1-sigpipe-verify`, #164): when `ssh-keygen -Y verify` ended before it read its stdin, canon, writing the payload into the pipe, was ended by SIGPIPE with no exit code and no JSON error, depending on timing. It now ends as a normal refusal (`STRATEGY_SIGNATURE_INVALID` and the other signature errors, exit code 2). The payload reaches `ssh-keygen`, and the stdin of a `git` call, as an unnamed temporary file instead of a pipe, so a `git` call with stdin now needs a writable temporary directory (`TMPDIR`). No code, field or declaration changes. Still open: `canon migrate` unpacking old reviews without a pin (`CatFile` in `migrate_legacy_pins.rs`) writes to a long-lived `git cat-file --batch` pipe and can still be ended by SIGPIPE if git exits while starting.

## 0.48.0 (2026-12-03)

### Changed

**A batch records the scenarios its own briefs let through** (`canon-0-48-batch-evidence-stale-brief`, #162): `canon evidence add --all-scenarios` judges each scenario against the briefs it answers to, as a single `evidence add` does, except that a single add also refuses on the 0.30-format brief of any change governing the subject, which the batch does not look at. A scenario whose own brief is not approved (`BRIEF_APPROVAL_REQUIRED`), changed after its approval (`BRIEF_APPROVAL_STALE`) or in the 0.30 format (`BRIEF_MIGRATION_REQUIRED`, which `--override-reason` never waived) is skipped and the others are recorded, with exit 0. Before, one such scenario refused the whole batch, so an unrelated brief blocked every chore of its subject.

- **New warning `BRIEF_SCENARIO_SKIPPED`**, one per skipped scenario in `meta.warnings` (a stderr line in the human form). It names the scenario, the brief, the reason and the approving call. It is in `canon schema --warnings`.
- **New field `data.briefSkipped[]`** in the `--all-scenarios` report (always present there, empty when nothing was skipped): `{scenarioId, briefs: [{change, subject, code}]}` per skipped scenario. The report's schema version is `1.2`, so `meta.schemaVersion` of `evidence add` is `1.3`. The skipped scenarios keep no evidence, so `canon gate check` still counts them and nothing turns green.
- **A batch in which every scenario is skipped is refused as before**, with the code of the most urgent reason (`BRIEF_MIGRATION_REQUIRED`, then `BRIEF_APPROVAL_STALE`, then `BRIEF_APPROVAL_REQUIRED`), and writes nothing. The refusals of the whole batch (a claimed `faithful` verdict over a failed case, a fabrication marker, `--from-ci`'s checks) are unchanged.
- **`canon status` says what a brief holds**: an entry of `data.subjects[].briefs[]` has `heldScenarios`, the number of the subject's scenarios `evidence add` stops for that brief (omitted when none), and the human form of the brief step says so. `statusVersion` stays `4`.
- **Unchanged**: a single `evidence add` (`--scenario`, `--task`), `evidence audit`, `--override-reason` on approval refusals, the gate, and an array or NDJSON `--input` batch, which still stops at its first failure. Not a breaking change: nothing is removed or renamed.

## 0.47.0 (2026-12-02)

canon 0.47 keeps every record in one place on the local disk and drops everything that chose another place. `tiers:`, `routing:`, `aging:` and `artifact_store:` leave `canon.yaml` for an optional `storage:` block, `canon tier age` and `canon artifacts move` are removed, and the Postgres and S3 clients go with their environment variables, error and warning codes, dependencies and CI jobs. It is BREAKING for callers: a `canon.yaml` that holds one of the four old keys is refused by every command that opens the record store until `canon migrate` has rewritten it. A repository that keeps evidence bytes only in an object store cannot be migrated until the bytes are on disk (see "Evidence bytes in an object store").

### Breaking

**Upgrade with `canon migrate`** (`canon-0-47-storage-local-mode`): `canon migrate` previews the rewrite and prints a `planDigest`, `canon migrate --commit --plan-digest <planDigest>` applies it, and `--revert` restores the file byte for byte from `.canon/migrate-backup/`. The commit removes the four blocks and the comment right above each, writes `storage:` where `tiers:` was (at the end of the file when there was none) and keeps every other byte of `canon.yaml`. It moves no file: `.canon/hot.db` and `.canon/ledger` stay where they are. A second run finds nothing to do.

**`canon.yaml` has one storage key.** The new block is optional; without it canon runs in local mode with `git` attachments.

```yaml
storage:
  mode: local        # the only value, and the value when the key is absent
  attachments: git   # git (default) or lfs
```

- **Old keys are refused.** A command that opens the record store and finds `tiers`, `routing`, `aging` or `artifact_store` exits 2 with `CONFIG_INVALID`, reason `STORAGE` and the key as the field, in one line that says to run `canon migrate`, and writes nothing. `canon init --check` does the same. `canon migrate`, `canon format`, `canon brief check` and `canon schema` do not open the store and do not refuse. There is no alias and no warning-and-continue path.
- **New values are a closed set.** `mode` is `local` and `attachments` is `git` or `lfs`. Any other value (`mode: remote` and `attachments: s3` included) and any other key under `storage:` is `CONFIG_INVALID`, reason `STORAGE`, with the key as the field. There is no remote mode in this release and no branch or hint for one.
- **Where a record lives is fixed.** It is not a setting.

| record | place | in git |
|---|---|---|
| `task`, `handoff`, `run` | `.canon/hot.db` (sqlite, one per working tree) | no |
| the other ten kinds | `.canon/ledger/` (latest version) and `.canon/archive/` (superseded versions) | yes |
| evidence attachment bytes | `.canon/artifacts/sha256/<digest>` | yes; through git LFS with `attachments: lfs` |
| learn parquet | `.canon/learn/` | no |

**What `canon migrate` does with the old values.**

| old setting | `canon migrate` |
|---|---|
| `tiers.hot` on Postgres, `tiers.cold` on S3, or a `routing` or `aging` entry that points at either | applies, with the warning `STORAGE_ROWS_NOT_CARRIED` naming the schema, the bucket or the entry (each counted once). canon reads no Postgres rows and no S3 objects: they stay where they are, and `.canon/hot.db` starts empty |
| `tiers.local.root` other than `.canon/ledger`, or `tiers.hot.path` other than `.canon/hot.db` | refuses (exit 2, `CONFIG_INVALID`, reason `STORAGE`, the key as the field); `canon.yaml` is unchanged. Move the directory to the default place and run again |
| a `routing` or `aging` entry that sends a ledger kind to a local place other than its own (`evidence: hot` on sqlite, `aging: { evidence: { to: hot } }` on sqlite, `task: local`) | refuses, the field is the entry: the rows are local and removing the entry would hide them |
| `routing.trajectory`, `aging.trajectory` | removed without a warning (the learn store is the parquet under `.canon/learn/`) |
| `artifact_store` on an object store | refuses: the bytes the gate reads are not on disk. See "Evidence bytes in an object store" |
| `artifact_store: { backend: local }`, or no `artifact_store` | applies |

**What is gone.**

| removed | 0.46 | 0.47 |
|---|---|---|
| `canon tier age` (the `tier` group) and `canon artifacts move`, and the option `--tier` | aged records between tiers; moved local blobs to an object store | refused, exit 2, nothing written, no replacement: the commands as unknown commands (`UNKNOWN_COMMAND`, as every unknown command is), the option as an unknown option (`USAGE`) |
| environment variables `CANON_PG_DSN`, `CANON_R2_BUCKET`, `CANON_R2_LOCAL_ROOT`, `CANON_R2_ROOT`, `CANON_S3_ENDPOINT`, `CANON_S3_BUCKET`, `CANON_S3_REGION`, `CANON_S3_ACCESS_KEY`, `CANON_S3_SECRET_KEY`, `CANON_REQUIRE_LIVE` | chose and credentialed the Postgres and S3 backends and made the live tests fail instead of skip | not read; setting one changes nothing |
| error codes `TIER_FAILED`, `TIER_INCOMPLETE`, `TIER_UNAVAILABLE`, `ARTIFACTS_MOVE_INCOMPLETE`, `ARTIFACTS_TIER_INVALID`, `ARTIFACTS_BLOB_CORRUPT`, `ARTIFACTS_BLOB_DENIED`, `RETENTION_TIERS_REQUIRED` | raised by the removed commands and by a tier that could not attach | not in `canon schema --errors --json` |
| error codes `RETENTION_TIERS_DENIED`, `_INVALID`, `_UNAVAILABLE`, `_CORRUPT` | a local cause or a tier | renamed `RETENTION_STORE_DENIED`, `_INVALID`, `_UNAVAILABLE`, `_CORRUPT`; `_CORRUPT` is a damaged parquet under `.canon/learn/` read by `purge` and `export --kind trajectory` |
| `CONFIG_INVALID` reasons `TIERS` and `ARTIFACT_STORE` | a wrong `tiers`/`routing`/`aging` or `artifact_store` section | one reason, `STORAGE` |
| warnings `DISPATCH_TIER_NOT_PERSISTED`, `LEDGER_KIND_ROUTED_AWAY`, `REPORT_TIER_NOT_READ_DIRECTLY`, `RETIRED_KIND_KEYS` | a run not stored, a kind routed off the gate's rung, kinds the report did not read, the 0.39 retired keys | not in `canon schema --warnings --json`; the one new warning is `STORAGE_ROWS_NOT_CARRIED` |
| `purge` output `rungs[]` (`rung`, `backend`) and `unavailable` | one entry per rung and a list of tiers that did not answer | `stores[]`, one entry per store: `store` is `ledger` or `hot`, with `matched` and `deleted` |
| `search` and `trace` output `index.unreadStores` | named the Postgres and object stores they did not read | not there: no store is unreadable by design |
| `hotStore` "may not exist" | absent when no hot rung was configured | always the path `.canon/hot.db` |
| the report's source `r2`, the view `stg_r2_records`, the seed parquet and the section `## Kinds not read directly` | read a local R2 mirror and named the kinds it could not read | `source_tier` is `git` or `hot`; every kind is read directly |
| the `.canon/r2` line of the `.gitignore` block `canon init` writes | written | not written (an existing line stays) |

**Evidence bytes in an object store (`artifact_store` on an object store).** canon 0.47 cannot read them and `canon migrate` refuses such a repository, because the bytes the gate reads would not be on disk. The owner of such a repository has two ways, and canon's code is the same for both. Stay on canon 0.46 until a remote mode exists: nothing changes, 0.45 keeps reading the object store. Or put the bytes on disk by hand and then migrate (canon has no command for the download):

1. Download every object under `<prefix>sha256/` of the bucket (the bucket is the one `tiers.cold.bucket_env` names, the prefix is `artifact_store.prefix`, the endpoint and keys are the ones your `CANON_S3_*` variables hold) into a scratch directory with any S3 client, for example `aws s3 sync "s3://$BUCKET/${PREFIX}sha256/" "$SCRATCH/objects/" --endpoint-url "$CANON_S3_ENDPOINT"`.
2. Write each object to `.canon/artifacts/sha256/<digest>`, the name without any extension. An object `<digest>.zst` is a single zstd frame of the bound bytes: `zstd -d -o .canon/artifacts/sha256/<digest> "$SCRATCH/objects/<digest>.zst"`. An object named `<digest>` with no extension is the plain bytes (written by canon before 0.40): copy it as it is. The digest is the sha256 of the plain bytes, so `sha256sum .canon/artifacts/sha256/<digest>` must print it.
3. In `canon.yaml` set `artifact_store: { backend: local }` (or delete the key). Then on canon 0.46 `canon artifacts verify --full` re-hashes every bound blob from the directory, and with `canon gate check` it must exit 0 before you go on.
4. Commit `.canon/artifacts/`: the bytes are git-tracked now. For large files set `storage.attachments: lfs` after the migrate (git-lfs required); a blob already committed as plain bytes stays plain, and `git add --renormalize` and `git lfs migrate` are your git commands.
5. Install canon 0.47 and run `canon migrate` (preview, then `--commit --plan-digest`).

canon deletes nothing in the bucket.

**Repositories that stay at risk.** Check these before you upgrade:

- A repository whose `artifact_store` names an object store (above) is refused until the bytes are local.
- A repository with rows in a Postgres hot tier or objects in an S3 cold tier migrates, but canon does not carry them: the warning `STORAGE_ROWS_NOT_CARRIED` names each. Read what you need with canon 0.46 or the database first. Of the nine working folders read before this release, none held rows there (canon's own repository never connected its Postgres), so the warning was the whole effect.
- A `tiers.local.root` other than `.canon/ledger`, a `tiers.hot.path` other than `.canon/hot.db`, or a `routing`/`aging` entry that puts a ledger kind in a local place other than its own is refused with the key or the entry named. Move the directory or the rows, then run again.
- A repository older than 0.30 (the 0.29 layout) must be moved up with canon 0.46 first. The step that re-keyed Postgres rows and S3 objects is gone with their clients, so 0.47 does not carry such a repository over.
- A script that sets one of the ten environment variables or runs `canon tier age`, `canon artifacts move` or a `--tier` option changes behaviour: the variables are ignored, the commands exit 2 with `UNKNOWN_COMMAND`, and the option exits 2 with `USAGE`.

### Added

- **`storage.attachments: lfs` stores evidence bytes in git LFS** (`canon-0-47-storage-local-mode`, scenarios `tier.local.09-10`). canon does not speak the LFS protocol: the bytes sit at the same path `.canon/artifacts/sha256/<digest>` and git's LFS filter turns them into a pointer on `git add`. canon writes `.canon/artifacts/.gitattributes` with `sha256/* filter=lfs diff=lfs merge=lfs -text` before it writes bytes (`canon migrate` adds the line too, and `canon init --check` fails when it is missing). `evidence add`, `review scenario --artifact` and `artifacts store` write only when `git lfs version` succeeds and `git config filter.lfs.clean` has a value; otherwise they exit 2 with `ARTIFACTS_STORE_REQUIRED` and write nothing. A blob file that is an LFS pointer (at most 1 KiB, starting `version https://git-lfs.github.com/spec/v1`, its `oid sha256:` the blob's own digest) is bytes not received: `artifacts verify` reports `lfs_pointer` (exit 1), `gate check` counts it as a violation, and `git lfs pull` fixes it. Read commands need no git-lfs. `ARTIFACTS_STORE_REQUIRED` keeps its name and now means this.

### Changed

- **`canon init --check` reports the storage block.** It lists a `storage` entry and opens `.canon/hot.db`: exit 1 when the file cannot be opened. `canon init` writes the `storage:` block and no `tiers:`, `routing:`, `aging:` or `artifact_store:`; the rest of the scaffold is the same.
- **A read of one kind opens only the store of that kind.** `canon query --kind evidence` runs when `.canon/hot.db` is damaged; `--kind task`, `handoff` and `run` fail by name. In a repository with no `.canon/hot.db` a read treats it as empty and does not create it. Records, exit values and every other `--json` field are those of 0.46.
- **The `AGENTS.md` block names the standing delegation** (scenarios `authoring.init.103-104`). The canon block that `canon init` writes, and `canon migrate` writes over an older block, says that where `.canon/policy.yaml` holds a `delegation:` grant for the role, an independent `canon review brief` that ended in `approve` with no open `blocker` finding is approved with `canon brief approve <slug> --delegated`, and that a reviewer records its P0 and P1 findings as `blocker`. The rule that a human answer approves a brief is unchanged.

### Fixed

- **`canon dispatch end` no longer leaves a lock that blocks the run** (`canon-0-47-storage-local-mode`, scenarios `dispatch.manifest.33-34`). The close lock `<run_id>.json.lock` was a file made with `create_new`: a hosting unit that was stopped or killed in the middle of a close left it, and every later `dispatch end` of that run was `DISPATCH_RUN_UNAVAILABLE` until someone deleted the file. The lock is now an OS advisory lock (`canon_store::file_lock::FileLock`, the one the repository write lock uses): the OS lets go when the holder dies however it died, so a file left behind blocks nothing, and the next close locks it and removes it. A close that finds the lock held still answers `DISPATCH_RUN_UNAVAILABLE` at once (exit code, `retryable` and the manifest bytes as before), and two closes started together still close once. The error text no longer tells you to delete the file.

### Contributors

- **Postgres, S3 and their CI are gone** (`canon-0-47-storage-local-mode`). `canon-store` loses `object_store`, `arrow` and `parquet` (`canon-learn` and `canon-report` keep their own), `bytes`, `futures`, `zstd` and the dev dependencies `async-trait` and `uuid`; `sqlx` keeps only `sqlite`, `chrono`, `json` and `runtime-tokio`, so `object_store` and the trees only it and the Postgres client held (78 of the 425 locked packages) leave `Cargo.lock` (`sqlx-postgres` stays in the lock as the unactivated optional dependency every `sqlx` 0.9 lists, and is not built); the features `live-pg` and `live-r2` do not exist. `test.yml` loses the job `live-tier` (and its entry in the path filter, in the `needs` of `record` and the live step of `clippy`), `publish.yml` loses the job `smoke-network`, and `docker-compose.yml`, `docker/`, the `justfile` recipe `live` and variable `live_env`, `scripts/release-smoke.sh network` and `scripts/lint-counts.sh`'s live pass are deleted. `scripts/check-release-workflow-safety.py`, its test and its fixtures no longer require `smoke-network`; `publish` waits for `smoke-binary` and `smoke-install`. The static binary makes no network call.
- **Scenarios.** 52 scenarios are retired and 2 move (the rung/backend pairing `tier.storage.01-07`, aging and move, unconnected tiers `tier.purge-preview.01-03`, object-store evidence `artifacts.object-zstd.01-10` and `evidence.add.118-120`, the old-key cases of `tier.retired` and `tier.retired-keys`, the report boundary warnings, `artifacts move` and `tier age`), the rest that spoke of tiers are reworded, and `tier.local.01-14`, `dispatch.manifest.33-34` and `authoring.init.103-104` are added (subject `tier-storage`, one success and one failure for each of the seven steps of the brief). `artifacts.object-zstd.11` and `.12` moved to `artifacts.prune.30` and `.31`, reworded to the local store.
- **Diff size.** About 440 files changed, +5.6k and −21.7k lines against 0.46.0 (the generated CLI spec, the conformance corpus and the skills copies included); the net is 16k lines fewer, most of it the Postgres, S3 and R2 tiers, the object store and the blob store.

## 0.46.0 (2026-12-01)

canon 0.46 is not breaking for callers: a repository with no `delegation:` entry in `.canon/policy.yaml` behaves exactly as in 0.45, and a caller has nothing to change. What is new is for the owner and the agents who work for them: the owner can delegate the approval of briefs to an agent role, and an independent plan review of the brief stands in for the human's answer.

### Added

- **Approval delegation** (`canon-0-46-approval-delegation`; additive: a repository with no `delegation:` entry behaves exactly as before, and nothing has to change). The owner can delegate the approval of briefs to an agent role while they sleep or are busy, and an independent plan review of the brief stands in for the human's answer:
  - a policy key `delegation:` in `.canon/policy.yaml` (`approver`, `to`, `acts: [brief-approve]`, `requires: clean-plan-review`), in force only while the policy is the approved one; an invalid entry gives no authority and `canon status` and `canon init --check` say the new warning `DELEGATION_INVALID` (the entry's position is the `field`); `canon brief approve` never approves a changed `delegation:` with a brief (`policyHeld`), the human's `canon policy approve` does; `canon init` writes only a commented example;
  - `canon review brief <change> --actor <id> --round <n> --verdict approve|revise --digest <change>=sha256:<hex>`: a plan review recorded as a `Review` with the optional field `plan` (`round`, `verdict`, `digest`), bound to the digest of the brief the reviewer read (`RELAY_DIGEST_STALE` for any other), with its findings in `canon finding add --review`; it is never a chore's sign-off and never replaces one in the fold, the archive or the repeat check; `canon query --kind review --change <id>` lists it;
  - `canon brief approve <change>... --as <role> --actor <id> --delegated`: no name, answer, relay tool or digest; canon grants it when the role holds an entry, the policy is approved, the latest plan review of the brief as it is now is an `approve` by another actor and none of its findings is an open `blocker`, and writes `Approved: <approver> <when> — "<canon's words>" (delegated to <role> <actor> under policy <digest> after review <id>) (brief sha256:<digest>)` (the marker is outside the digest); the new error `DELEGATION_REQUIRED` names the condition in its `reason` (`NO_GRANT`, `POLICY_UNAPPROVED`, `NO_REVIEW`, `REVIEW_REVISE`, `SAME_ACTOR`, `OPEN_BLOCKER`) and writes nothing;
  - `canon status`, `canon brief show` (`data.delegation[]`, `data.approval.delegation`), the hint of `ACTOR_DENIED`, the role guides and the dashboard's briefs page (a panel of its own, apart from the relayed ones) say where a delegation stands; `canon schema --as orchestrator` lists `brief approve` and `canon schema --as reviewer` lists `review brief`.

## 0.45.0 (2026-11-20)

canon 0.45 is a tests-only chore release: it is not breaking for callers. canon's commands, output, exit values and records are the same as in 0.44, and a caller has nothing to change. What changes is for contributors: the tests no longer assert the wording of an error `message`, `hint` or `effectNote`. They assert machine tokens (warning codes, ids, reason names, file names) instead, the tests that only pinned prose are deleted, and no product text is touched.

### Contributors

- **Tests no longer assert the wording of an error `message`, `hint` or `effectNote`** (`canon-0-45-test-cleanup-2`; canon's behaviour, output, exit values and records do not change, and no product text is touched). Every test line that read one of those fields was classified: 27 lines now assert machine tokens (warning codes, ids, reason names, file names, `line N`) instead of prefixes, punctuation and count formats; 13 lines were deleted (echoes, duplicates, a hunt for old names, third-party error wording, a `Debug` text); 8 tests were deleted (a scan of the source text for hints, a test of that scan, two that read back the arguments they had just passed, the `items()` prose pin, and a duplicate of the removed-spelling table); 2 scenarios were reworded (`atip.contract11.10`, `context.capability.54`). No scenario was retired. The flaky `write_lock` test `a_call_that_found_the_lock_file_leaves_it_and_a_second_guard_keeps_what_the_first_made` took the same lock file again with no wait right after dropping the guard; `flock` belongs to the open file description, and a thread that spawns `git` meanwhile leaves a forked child holding a copy until it execs, so the lock can outlive the drop. The re-take now waits up to 5 seconds, as its neighbouring test already did.

## 0.44.0 (2026-11-19)

canon 0.44 is not breaking for callers: `canon search` and `canon trace` return the same results, exit values and records as in 0.43 and use far less memory (on canon's own repository, `search approval --json` peaks at 118 MB instead of 596 MB with a fresh index, and `trace <sha> --json` at 137 MB instead of 613 MB), and an index built by 0.43 is reused as it is. A caller has nothing to change. What changes is for contributors: CI and the release build once. A push to main no longer re-runs `test.yml` on a tree a green pull request already tested, an ordinary pull request builds one release row instead of four, and `publish.yml` no longer compiles anything: it finds the successful `build-native.yml` run of the tree it publishes, verifies that run's artifacts against an attested manifest and packages them (a tree no run built is refused with a verdict and the command that fixes it).

### Changed

- **`canon search` and `canon trace` hold far less memory** (`canon-0-44-search-memory`; results, exit values, records and the index file do not change). The two commands now read the archive's old versions one at a time and keep only their key, digest, time and review-loop fields, keep one copy of each current record, and no longer copy bodies into the trace's items. Peak memory on canon's own repository (`.canon` 269 MB, Linux release build): `search approval --json` 596 MB → 118 MB with a fresh index and 890 MB → 188 MB with none, `trace <sha> --json` 613 MB → 137 MB with a fresh index; `status` is unchanged (116 MB → 114 MB). An index built by 0.43 is reused as it is, and the reverse.

### Contributors

- **A release builds its binaries once** (`canon-0-44-release-build-once`; canon's binary, commands, output and records do not change). `build-native.yml` is the one workflow that compiles: a new `manifest` job writes `build-manifest-<tree>` (the tree of the checked-out ref, the sha256 of the four binaries and of every man page) and attests it. `publish.yml` no longer builds the dashboard, the man pages or the four rows: its job `fetch-build` finds the successful `build-native.yml` run of the tree it publishes (`scripts/release-build.py find`), downloads that run's artifacts, verifies them against the attested manifest, reads each binary's floor, and uploads them again for `package` and the smokes. A tree no run built is refused with a verdict (`no_run`, `in_progress`, `tree_mismatch`, `expired`, `run_not_green`, `foreign_repo`, `wrong_workflow`, `incomplete`, `checksum_mismatch`, `attestation_invalid`) and the command that fixes it: `gh workflow run build-native.yml --ref <ref>`, then `gh run rerun <run> --failed`. The artifacts of `build-native.yml` are kept 14 days (the dashboard's 1, `publish.yml`'s copies 7, `npm-tarballs` 30) instead of the 90-day default, and `canon/skills/`, `bun.lock` and the root `package.json` now make a pull request build. The workflow's name is `Build Native` (it is no longer test-only).

- **CI builds less and tests a tree once** (`canon-0-44-ci-optimize`; canon's binary, commands, output and records do not change). A push to main no longer runs `test.yml` on a tree a green pull request run already tested: that run's last job `record` uploads `tested-<tree>`, and the first job `tested` of a push to main finds it (`scripts/ci-tested.py`: a valid marker of this repository's `test.yml` `pull_request` run that concluded `success`; anything else, or an answer it cannot read, runs everything). A push that is tested only fills the caches (the five cache jobs restore, and build and save only when the exact key was not restored). An ordinary pull request builds one row of `build-native.yml`, x86_64 musl (`scripts/build-scope.py` writes `mode`: `quick`); a change to `Cargo.lock`, a `build.rs` or `.cargo/` builds the four rows (`native`); a `release/` pull request and a manual run build the four rows, the man pages, the dashboard and the manifest as before (`release`), and the man pages and the manifest build only there. The build caches are restored in every run and saved only by a `release/` pull request run or a manual run, after `scripts/ci-strip-workspace-build.sh --target` took the workspace crates' output out, so they stop piling up per pull request. In `offline` the gate runs before `cargo test --workspace`, and `live-tier` prepares the docker images while cargo builds the tests. `scripts/check-release-workflow-safety.py` keeps these shapes.
## 0.43.0 (2026-11-18)

canon 0.43 is a chore release: it is not breaking for callers. canon's commands, output, exit values, records and declaration (`atip/1` 1.6) are the same as in 0.42, and a caller has nothing to change. What changes is for contributors who build canon from source: the toolchain is Rust 1.100.0 (`rust-toolchain.toml`, `rust-version`), the atip crate is `atip-crate-v0.3.2` and the checker is the pre-built `@journeykit/atip-check` 0.4.1 installed by `just atip-install` (no Rust needed for it), and the tests compare machine fields only (verdicts, codes, exit values, records), not the wording of messages, CI files or documents. The release workflows also publish tarballs by a `./` path (the `v0.42.0` tag run stopped on that), and a dry run runs the publish command.

### Contributors

- **Building canon from source takes Rust 1.100.0** (`canon-0-43-rust-1-100`; canon's behavior, output, exit values, records and declaration do not change). A pinned toolchain moves from 1.99.1 to 1.100.0, the workspace declares `rust-version = "1.100.0"` (the eleven crates inherit it), and the aarch64 musl release row builds in `rust:1.100.0-alpine3.24` pinned by digest. The checker is still the pre-built npm binary, so installing it needs no Rust. The CI cache no longer restores the `target/` of the time before the toolchain hash was in the key.

  | | before | after |
  | --- | --- | --- |
  | `rust-toolchain.toml` `channel` | `1.99.1` | `1.100.0` |
  | `rust-version` | not declared | `1.100.0`, in `[workspace.package]`, inherited by the eleven crates |
  | aarch64 musl image | `rust:1.99.1-alpine3.24@sha256:44819b27…9383` | `rust:1.100.0-alpine3.24@sha256:de1e0058…affb` |
  | CI job name | `clippy 1.99.1 and visibility rule` | `clippy and visibility rule` |
  | `map_unwrap_or` sites (clippy 1.100 widened it to `.map(f).unwrap_or_default()`) | 0 on 1.99.1; 129 in 71 files on 1.100.0 | 0, rewritten to `.map_or_default(f)` |
  | cargo lints on 1.100.0 | two warnings | none: `repository` removed from `[workspace.package]`, unused `canon-fmt` removed from `canon-gate` (`Cargo.lock` loses that one line) |
  | `scripts/ci-strip-workspace-build.sh` | `cargo clean -p`, then a delete by name | `cargo clean -p` only: nothing carrying a crate's name is left on the 1.100 layout |
  | cache `restore-keys` | the toolchain-hash line and an old `canon-test-<job>-cargo-` line | the toolchain-hash line only |

- **canon's atip crate is `atip-crate-v0.3.2` and the checker is the pre-built `@journeykit/atip-check` 0.4.1** (`canon-0-43-atip-0-3-2`; canon's output does not change: the answers of `canon schema --json`, every `schema <command> --json` and `--schemas --json`, `schema --errors --json` and `--warnings --json` are the same bytes before and after, sha256 `ac14c89211aeef2cc87eb8273a5d66f99ce5006d8c70d9663265d8581249c061` over 165 lines). The crate is still a git dependency pinned by `Cargo.lock`. The checker is no longer built from source: `tools/atip-check/` holds a `package.json` and a `bun.lock` (bun 1.3.14, `lockfileVersion` 1, the sha512 of `@journeykit/atip-check` and of its three platform packages), `just atip-install` and the CI job `atip` run `bun install --frozen-lockfile` there, and the recipes `atip` and `atip-deep` and the job call `tools/atip-check/node_modules/.bin/atip` by path, so an `atip` on `PATH` never stands in for it. The checker needs Rust 1.100 to build from source, which canon's toolchain (1.99.1) is not; the pre-built package does not depend on the toolchain. The contract flag is gone from the job and the recipes (the checker follows the fixture's `contractVersion`, which stays `1.6`); `--jobs 4` runs independent calls at once and the report does not depend on it (74 MUST passed, 0 failed, 0 unprovided, 8 not applicable and the one `L1.one-meaning-values` advisory for `--kind`, the same 95 rows at `--jobs 1`). The spec patch `v1.6.1` changes no rule, so canon still declares `1.6`.

  | | before (0.42) | after |
  | --- | --- | --- |
  | `atip` crate | `atip-crate-v0.3.0` | `atip-crate-v0.3.2` (declares no `rust-version`; the next release declares `1.99`) |
  | checker | `atip-check-v0.3.0`, `cargo install --git … --locked`, cached | `@journeykit/atip-check` 0.4.1, pre-built, `bun install --frozen-lockfile` |
  | checker flags | `--level L2`, the contract flag at `1.6`, `--deep` | `--level L2 --jobs 4 --deep` |
  | check step on the dev box | not measured | 3 min 57 s at `--jobs 1`, 2 min 41 s at `--jobs 4` |
  | CI job `atip` | at most 7.7 min with the checker built from source and cached (`canon-0-42-ci-refresh`) | no checker build and no checker cache step |
  | output of `canon schema …` | sha256 `ac14c892…c061` | the same |

  The tests that read the wording of the workflow, the `justfile` and the install lines are gone (the scenarios `atip.check.43`, `atip.claim14.13`, `atip.claim14.14`, `atip.claim15.11`, `atip.claim16.11`, `atip.claim16.12`, `atip.claiml2.07`); what is kept is the data: the fixture's `contractVersion` and the tree's `meta.contractVersion` equal the declared minor (`atip.claim15.10`, now under `atip-contract`).

- **The test suite catches only what a consumer sees** (`canon-0-43-test-cleanup`; only tests, scenarios, CI and scripts changed: canon's output, exit values, records and declaration are the same, and `canon skills show canon-report-dashboard` loses one sentence). 176 tests are deleted (4,157 before, 3,981 after; 141 the plan named, 35 more that the sentence sweep and the review left with no assertion), 122 scenarios retired with them (119 planned, three more: `atip.readwrites.06`, `skills.install.74`, `atip.reasons.02`) and twelve reworded or retagged (`atip.optionvalues.16` moved to `atip-schema`). The tests that went read CHANGELOG text, guides, the README and the website, hunted old names, held the 0.35 code table, checked the wiring of `test.yml` and the `justfile`, tested other tests' checks, or asserted one contract in several binaries. `atip_claim14/15/16` read the command documents in process instead of starting `canon schema <command>` for each, `atip_l0_26` is the one test of the declared minor, and a count that only followed a declared list is now `!is_empty()`. No test compares a sentence: error `message`, `hint`, `effectNote`, warnings and help are not asserted, and the conformance replay, `cli_spec` and `docs_generated` compare the machine fields (codes, fields, exits, names, option and command cells) with the prose positions left out; the expected files, the spec and the generated blocks are still written in full. The `rule_calls.jsonl` digest no longer hashes the searcher's source (every row's `digest` changed, no call did) and one freshness test remains. The `grammar-mutation` CI job and `scripts/check-mutations.sh` are gone, the three-callers step and `just test-callers` run `-p canon-cli --lib`, `packages/dashboard/test/panel-copy.test.ts` is deleted, and the release checker's tests assert verdicts and no longer require the `recovery=true and dry_run=false` guidance. Before the change (CI run 43894845013, `offline` job): 27.4 min in total, `cargo test --workspace` 20 min 50 s, the three callers 1 min 50 s, `grammar-mutation` 2 min 28 s; the values after it are those of the pull request's `Test` run. The 38 older briefs whose flow steps lost their only scenario still block a later re-ship of their subjects (`brief.flow-uncovered`, `brief.flow-no-failure`); this change does not re-ship them.

- **Release hardening: the native build runs on big release PRs, the dry run runs the publish command, the checker has fewer holes** (`canon-0-43-release-hardening`; canon's binary, commands, output and ledger do not change: `build-native.yml`, `publish.yml`, the release checker and its tests, one script and this file).
  - **The native build runs on a release PR.** `build-native.yml` filtered pull requests by `paths:`, and GitHub reads only the first 3,000 changed files: the 0.42 release PR changed 4,043 files, the first one in the filter was the 3,638th, and the workflow did not run (21 of the last 40 merged PRs skipped it, 8 of them big ones). The filter is gone. A first job `scope` (`scripts/build-scope.py`) reads the whole change with `git diff --no-renames`, and `dashboard`, `man` and `build` wait for it and skip only when it says `skip=true`: a manual run, a pull request from a `release/` branch and a change it cannot list all build; a pull request that touches none of `crates/`, `packages/dashboard/`, `.cargo/`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.github/workflows/`, `.github/actions/` or `scripts/` skips the builds and stays green.
  - **A dry run runs the publish command.** The five `npm publish` steps were skipped in a dry run, so the `tarballs/x.tgz` mistake that stopped the 0.42.0 tag run could not show in one. Each step now sets `NPM_CONFIG_DRY_RUN` (`true` for a manual run with `dry_run`, `false` for a tag push and for `dry_run=false`) and runs the same command a release runs; npm publishes nothing. The variable is on those five steps only: on the job it would also stop `npm install -g npm@…` installing. A dry run still cannot prove the token's write access, trusted publishing, the provenance signature or a version already on npm.
  - **A recovery for a macOS runner that never comes.** The header of `publish.yml` says what it looks like (the `Build - aarch64-apple-darwin` job `cancelled` after about 15 minutes with no step run, `not acquired by Runner`) and what to do: `gh run rerun <run id> --failed`, no retag; nothing was published, and a rerun of a tag run goes on to publish for real. The macOS arm64 row moved from `macos-26` to `macos-15` (both release workflows and the checker's allowed labels): `macos-26` was not assigned a runner in either attempt of the 0.43 dry run, which is the move the owner decided on. The binary's deployment target stays 15.0 and the binary check still reads it.
  - **The release checker.** It refuses `paths`/`paths-ignore` on the `build-native.yml` pull request trigger, a missing `scope` job, a build job that does not wait for it or that runs only on a positive value; a publish step whose `NPM_CONFIG_DRY_RUN` does not read `false`, `true`, `false` for a tag push, `dry_run=true`, `dry_run=false`, an `if:` on `dry_run`, `--dry-run` written in the command, and the variable anywhere else (any case, `npm_config_dry_run` or `npm_config_dry-run`, a job, the workflow, another step, `$GITHUB_ENV`, `npm config set dry-run`). It counts `npm whoami` in any form (`npm --loglevel=error whoami`, `env FOO=1 npm whoami`, `command npm whoami`, `timeout 30 npm whoami`, a line continuation) and requires each to be under `if [ -n "$ABSENT" ]`. It reads `TARBALL` with any quoting and `export`, `declare`, `readonly` or `local` in front, and refuses a value that does not start with `./`, `../` or `/`, one that starts with a command substitution, and `TARBALL` from a step `env:`, `$GITHUB_ENV`, `for`, `read` or `printf -v`. Its tests assert accept or refuse only.

### Fixed

- **The release publishes its tarballs by a `./` path.** The `v0.42.0` tag run stopped at its first publish: `npm publish tarballs/<file>.tgz` reads `tarballs/<file>` as a GitHub repository and ran `git ls-remote`, so nothing was published. `publish.yml` now names `./tarballs/…`, and `scripts/check-release-workflow-safety.py` refuses a `TARBALL` path without `./`, `../` or `/` in front. Release workflow only; canon's binary does not change.

## 0.42.0 (2026-11-16)

canon 0.42 lets a human set a change aside and makes the release binaries say the floor they run on. `canon change defer` is for "not this release", `canon change drop` for the end, `canon change reopen` brings a deferred change back; a closed change drops out of what the subject and the gate require, and its evidence, reviews and findings stay. The binaries: static musl Linux on x64 and a new arm64 package, a static Windows C runtime, and macOS 15.0 or later. It is BREAKING for two callers. On macOS 11 to 14 the 0.42 binary no longer runs (stay on canon 0.41 or move to macOS 15). A repo that closes changes needs one more `routing:` line in `canon.yaml`, `change_state: local` (`canon migrate` adds it, `canon init` writes it), and canon 0.41 and older refuse a `canon.yaml` that has it. Every other caller has nothing to change: a repo without the line runs the other commands as before, the Linux and Windows binaries run on more hosts than they did, and the CI and test-cost changes touch no output of canon. The caller note below says what each caller does.

### Added

- **`canon change defer`, `canon change drop` and `canon change reopen`** (`canon-0-42-change-drop`, scenarios `change.drop.*`): the three leaves a human decides, so the human-only leaves are now six (`brief approve`, `policy approve`, `divergence accept`, `change drop`, `change defer`, `change reopen`). Each takes `--reason`, `--ref` (repeatable), `--approver`, `--relayed-via`, `--actor`, `--dry-run` and `--input`. An agent role is refused with `ACTOR_DENIED` unless it relays the human's answer with `--relayed-via <the question tool>` and `--actor`, and a repo with `approval: { relay: deny }` refuses that too. Defer is for "not this release", drop is the end (a dropped change is never reopened), a deferred change is reopened with `canon change reopen`, and a shipped change cannot be closed. The guides `role-planner`, `role-orchestrator` and `canon-subject`, `--help`, the generated spec `docs/cli/canon.cli.json` and the conformance expectations say how to ask the human and record the answer.
- **A record kind, `change_state`** (the thirteenth), written by the three leaves in the ledger: `canon query --kind change_state` reads it (`--change <slug>`, `--status deferred|dropped|reopened`, `--history` adds the records before a reopen) and `canon search --kind change_state` finds it by the words of the reason.
- **`CHANGE_CONFLICT`** (exit 2, nothing written), with the reasons `SHIPPED` (the change shipped), `CLOSED` (already closed; also `brief approve` and `scenario new --flow <F-id> --change <change>` on a closed change), `DROPPED` (a dropped change is not reopened) and `NOT_DEFERRED` (reopen of a change that is not deferred).
- **`CHANGE_RECORDS_KEPT`**, a warning of the three leaves: the evidence, reviews and findings of the change stay and are listed.
- **`CHANGE_HISTORY_MISSING`**, a warning of `canon status`: git history is too short to read when a closed change's brief was first committed (a shallow clone), so the scenarios that change made stay required; `git fetch --unshallow` reads it.
- **The advisory `closed_change` of `canon gate check`**: one line per closed change and per scenario it set aside; it never fails the gate.
- **`setAsideChanges` and `setAsideScenarios` in `canon status --json`** (`data.subjects[]`, omitted when empty): the changes a human closed that the subject adopted, and the scenarios only closed changes made. `statusVersion` stays 4.
- **A new `canon migrate` step**: for a `canon.yaml` whose `routing:` has no `change_state` line the preview says the line `change_state: local` and its line number; `canon migrate --commit --plan-digest <digest>` adds that line only, and `canon migrate --revert` restores the file. The step is open to every role.

### Changed

- **`canon.yaml`'s `routing:` needs one more line, `change_state`**: `canon migrate` adds `change_state: local` and `canon init` writes it (the skeleton writes all thirteen record kinds). Without it the three leaves and `canon query --kind change_state` are refused (`CONFIG_INVALID`, reason `TIERS`, hint `canon migrate`).
- **The `APPROVED_BRIEF` hint** of `canon subject unadopt` names the human's `canon change defer` and `canon change drop` for taking an approved change out of the work.
- **`CHANGE_ARGUMENT_INVALID`** describes and hints four leaves (`change new`, `change defer`, `change drop`, `change reopen`).
- **`brief approve` after a reopen writes a new line**: the `Approved:` line from before the reopen is not read as an approval, so a reopened change needs a new answer.

**Release binaries keep the floor they declare: static Linux (musl) on x64 and arm64, macOS 15.0, a static Windows C runtime** (`canon-0-42-release-portability`; canon's commands, output and ledger do not change, the same source gives the same behaviour). What changes is where the binaries run and which packages are published.

- **macOS 15.0 or later only: macOS 11 to 14 are no longer supported, from 0.42.** The binary's deployment target was 11.0 only because that is rustc's default; it is now `MACOSX_DEPLOYMENT_TARGET=15.0`, written in both release workflows, and the release fails if the built binary's `minos` is anything else. The macOS build is arm64 only, as before (no Intel mac).
- **Linux is a static binary that runs on any libc.** `@journeykit/canon-core-linux-x64` is now a static musl binary (`x86_64-unknown-linux-musl`), not a glibc one: it runs on Debian 12 (glibc 2.36), RHEL 9 and Amazon Linux 2023 (glibc 2.34), `ubuntu-22.04` and Alpine, where 0.41 died with `GLIBC_2.39 not found`. The release fails if the binary has an interpreter or a needed shared library. The launcher no longer asks which libc the host has (`CANON_LIBC` is gone) and the Linux packages carry no `libc` filter. musl builds use jemalloc as the allocator (`tikv-jemallocator`, a musl-only dependency: macOS and Windows builds and their dependency trees do not have it); on aarch64 it is built with 64K pages (`JEMALLOC_SYS_WITH_LG_PAGE=16`) so it runs on 4K, 16K and 64K page kernels. Measured on aarch64 with musl alone `gate check` takes 1.00 s against 0.76 s on glibc; with jemalloc 0.64 s.
- **Linux arm64 is a platform: `@journeykit/canon-core-linux-arm64`** (static musl, `os: linux`, `cpu: arm64`). Before, a Linux arm64 user got `no binary found for linux/arm64` from the launcher. Its first publish needs `NPM_TOKEN` (the package is not on npm yet, so trusted publishing cannot publish it), and it is published first among the platform packages.
- **The Linux arm64 binary is built in an Alpine image.** The release builds `aarch64-unknown-linux-musl` on the arm runner (`ubuntu-26.04-arm`) inside a `rust:1.99.1-alpine3.24` image pinned by digest (`docker run` in the build step; checkout, cache and upload stay on the host), because Ubuntu's `musl-gcc` wrapper cannot compile jemalloc there (`tikv-jemalloc-sys`: `atomic_memory_order_relaxed undeclared`). The binary is the same static musl one, with jemalloc on 64K pages; the x86_64 binary is still linked on the Ubuntu host with `musl-tools`.
- **Windows needs no Visual C++ redistributable.** The msvc build links the C runtime statically (`+crt-static`, set in `.cargo/config.toml`); the release fails if the binary imports `VCRUNTIME*`, `MSVCP*` or `CONCRT*`. The UCRT is part of Windows. Windows is x64 only, as before.
- **Release checks.** Both release workflows run on pinned runners (`macos-26`, `ubuntu-26.04`, `ubuntu-26.04-arm`, `windows-2025`, never `-latest`) and every build row reads its binary with `scripts/check-release-binary.py` (it also runs locally on any npm package's binary). `publish.yml` packs the five packages once with `npm pack`, smokes them before anything is published and publishes those tarballs (`npm publish "$TARBALL" --provenance --access public`, `--tag next` for a prerelease): the binary in `debian:12` and `alpine` containers (`--version`, `skills show`, `search`, `gate check`), the installed tarballs in Node containers, and the network path (postgres by host name on a docker network, S3 over TLS rejecting a fake key), on x64 and arm64 each, images pinned by digest. A manual run of `publish.yml` takes `dry_run`, true by default, and then builds, checks, smokes and packs but publishes nothing; a tag push always publishes. The pre-flight reads `npm view` for every package and runs `npm whoami` only while some package is not on npm. `scripts/check-release-workflow-safety.py` checks all of this, and that every job of the four workflows has `timeout-minutes`.

**Callers:**

- A closed change drops out of the requirements.
- A subject that ships while a change is deferred ships without it, so a human can still drop that change (`SHIPPED` refuses only a change a subject shipped while it was open); a ship after `canon change reopen` counts.
- A repo without the `change_state` line under `routing:` runs `canon migrate` before the closing commands.
- `canon migrate` or the 0.42 `canon init` adding `change_state` makes canon 0.41 and older refuse the `canon.yaml` with `CONFIG_INVALID`; to go back, delete the `change_state:` line under `routing:` by hand. `canon migrate --revert` restores the file only right after the `canon migrate --commit` that added the line (a repo set up by 0.42 `canon init` has no backup, and a revert after any later change to the repo is refused). 0.41 does not read the closings, so closed changes are required again.
- A repo that wrote `.canon/ledger/*` into `.gitignore` by hand adds `!.canon/ledger/kind=change_state/`, or a new clone requires the closed change again; the `.gitignore` of `canon init` does not ignore the ledger whole.
- On macOS 11 to 14, canon 0.42 does not run (the binary's `minos` is 15.0): stay on canon 0.41 or move the host to macOS 15 or later. macOS 15 and later, Windows x64 and Linux x64 and arm64 hosts have nothing to change.
- A Linux caller (x64, and now arm64: `@journeykit/canon-core-linux-arm64`) runs the same static binary on any libc, Alpine and glibc 2.34 included; a script that set `CANON_LIBC` drops it (the launcher no longer reads it). A Windows caller needs no Visual C++ redistributable.

### Contributors

**CI saves its cache on main only, has time limits and cancellation, and uses current pinned actions and a pinned runner** (`canon-0-42-ci-refresh`; CI only: canon's binary, output and ledger do not change, tests still run as `cargo test`). `.github/workflows/test.yml`: the six cache jobs (`offline`, `clippy`, `atip`, `grammar-mutation`, `bench-shape`, `live-tier`) restore on every run by `canon-test-<job>-deps-<hash of rust-toolchain.toml>-<hash of Cargo.lock>`, else the newest `deps-<toolchain hash>-` cache, else the newest `canon-test-<job>-cargo-` one (the old whole-`target/` caches, a bridge for the first run). Only a push to main saves one, only when the restore was no exact match and the job's build step succeeded (a failing test still saves; a failed `cargo fetch` does not), and what is saved is the dependency build alone: `scripts/ci-strip-workspace-build.sh` removes the workspace crates' own output first (the `offline` job now builds with `cargo test --workspace --locked --offline --no-run` before running, and writes what the cache restored and what it saved to the run summary). Every job of the four workflows has a `timeout-minutes` (three times the longest measured run, rounded up to 5); `test.yml`, `build-native.yml` and `pr-guard.yml` cancel a pull request's earlier run on a new push (a push to main is never cancelled, `publish.yml` has no `concurrency`). External actions move to their latest releases, each pinned by full SHA with its exact version in the comment: `actions/cache` v6.1.0, `actions/upload-artifact` v7.0.2, `actions/download-artifact` v8.0.2 (it fails by default on a hash mismatch), `actions/setup-node` v7.1.0, `actions/checkout` v7.0.1 and `oven-sh/setup-bun` v2.2.0 (unchanged). The jobs of `test.yml` and `pr-guard.yml` run on `ubuntu-26.04` instead of `ubuntu-latest`, the image every measured time and size came from; the release workflows' labels are `canon-0-42-release-portability`'s. `.github/actionlint.yaml` declares the label for actionlint versions that do not know it yet.

**Six heavy test binaries stop searching and re-scanning during the test** (`canon-0-42-test-cost`, a chore: only test code changed; `src/`, `Cargo.lock`, the generated spec and `conformance/` are untouched, and canon's behaviour, output and exit values are the same).

- The sweeps of `atip_check_order` and `arg_rules` read the calls that break or meet a rule from `crates/canon-cli/tests/atip/rule_calls.jsonl` instead of searching every set of the arguments a rule names (`evidence add` alone has 262,144). Every row carries a digest of what the search read (the rules, the arguments they name, the example words, the text of the searcher in `tests/rule_support/search.rs`, the `atip` revision in `Cargo.lock`); a row made from other inputs, a missing row, an extra row or a call that no longer breaks its rule fails the test and says how to make the table again. A test never falls back to searching; `atip_constraints_13` still searches, for its seeded document.
- Make the table with `just rule-calls` (`CANON_BLESS_RULE_CALLS=1`); `just rule-calls-check` makes it again and fails when it differs from the repository's (run it once before a release, like `just atip-deep`).
- `atip_validate` asks each distinct domain once (29 for the 220 declared; the key is the whole domain value) and prints its counts; `schema_codes` scans the sources once for its four tests and reads the command documents in process; `input` and `schema_doc` read declarations in process where they only read them, and `schema_doc` runs the two tests that check the printed bytes on six threads.
- Measured on the shared sandbox box (12 cores, load 4-6 from other jobs; CPU = user + system, median of three `cargo test -p canon-cli --test <binary>`, debug profile, same build):

| binary | CPU before | CPU after | finished in, before | after |
|---|---:|---:|---:|---:|
| `atip_check_order` | 433 s | 126 s | 90 s | 18 s |
| `arg_rules` | 541 s | 252 s | 101 s | 102 s |
| `atip_validate` | 115 s | 19 s | 115 s | 19 s |
| `schema_codes` | 88 s | 1.3 s | 23 s | 1.1 s |
| `schema_doc` | 50 s | 93 s | 35 s | 13 s |
| `input` | 109 s | 53 s | 37 s | 16 s |
| sum | 1,335 s | 543 s | | |

`schema_doc` has no CPU saving: its two byte-level tests still start the binary, and on six threads on a loaded box the CPU time rose while the time to finish fell. `arg_rules` finishes in the same time because `atip_constraints_19` (about 1,450 starts of `evidence`) is serial and out of this change. Under nextest (one process per test, one test at a time) the five searching tests of `atip_check_order` and `atip_constraints_03` took 118, 73, 120 and 107 s (`atip_checkorder_05`, `07`, `08`, `12`) and 55 s before, and 13, 1.1, 2.8, 1.4 and 8.5 s after; the sum over `atip_check_order` went from 432 s to 37 s.

## 0.41.0 (2026-11-14)

canon 0.41 declares atip/1 1.6 (the `atip` crate and the checker at 0.3.0, CI and the `atip` recipes at `--contract 1.6`) and fixes a flaky pre-dispatch hook test. It is not BREAKING for callers: a 1.5 caller has nothing to change (ATIP 15.10), the documents keep the shape they had, and only the declaration strings (`meta.contractVersion`, `meta.schemaVersion`) read `1.6` where they read `1.5`. The test fix: the pre-dispatch hook test takes a closed pipe (EPIPE) when the hook exits before reading stdin.

### Changed

**canon declares atip/1 1.6 and takes the `atip` crate and the checker at atip v1.6.0** (`canon-0-41-atip-1-6`, scenarios `atip.claim16.01-14`; atip/1 spec 4.1.1, 9.7.6, 15.1, 15.7, 15.10, annex-schema S1 item 4 and S2 rules 18 and 19). Every envelope says `meta.contractVersion` `1.6`, a `schema` answer says `meta.schemaVersion` `1.6`, and the tree still claims level `L2`. Nothing else in what canon prints moved: measured over the 217 answers of `canon schema` (the tree for each role, the 78 command documents, the 27 group documents, each `--schemas`, `--errors`, `--warnings`), the 0.40.0 binary and this build differ in the declaration strings (`contractVersion`, `schemaVersion`) alone, and the build with the crate at 0.3.0 and the declaration still at 1.5 prints the same bytes as the build before it. Option names, value names and the `--help` usage lines are as they were.

| | 0.40 | 0.41 |
|---|---|---|
| the declaration: `meta.contractVersion` of every envelope, `meta.schemaVersion` of a `schema` answer | `1.5` | `1.6` |
| crate (`Cargo.toml`) | `atip-crate-v0.2.0` | `atip-crate-v0.3.0` |
| checker (CI, `just atip-install`, `just atip`, `just atip-deep`) | `atip-check-v0.2.0`, `--contract 1.5` | `atip-check-v0.3.0`, `--contract 1.6` |
| options that declare `commaList` | 0 (not a member of 1.5) | 0 |
| `pathShape` in the tree | none (not a member of 1.5) | none |
| longest path (command words) | two words | two words |
| option names with two meanings (a name with two value names or two value kinds) | 0 | 0 |
| SHOULD advice of the checker (`L1.one-meaning-values`) | `--kind` (`gate promote` and `purge`) | `--kind` (the same one) |

**Callers:** a 1.5 caller has nothing to change (spec 15.10: every 1.6 tool takes the values a 1.5 caller gives, one per occurrence): the documents have the shape they had, canon declares neither new member and no option changed its name, its value name or its values. A caller that compares the declaration as a string reads `"1.6"` where it read `"1.5"`, as it did at 1.4 to 1.5 in 0.37. No digest, signature or stored record holds the declaration (the plan digest, the approval payload, the brief digest, the context pack id and the skills lock do not), so none changes; the committed files that carry it are the generated spec `docs/cli/canon.cli.json` and the conformance expectations, which this change regenerates. A comma list still fails as it did in 0.40: `--harness claude,omp` is `USAGE` with `received` `claude,omp`, and `{"harness":["claude,omp"]}` in `--input` is `INPUT_INVALID` at `/harness/0`; give one `--harness` per value.

**Not used:** `commaList` is not declared by any option, because canon does not split a repeatable option's value at a comma (`--harness`, `--kind`, `--scenario` and `--digest` could, the other four repeatable options take values that may hold a comma): a declaration must move with the parser, and the checker's `L1.comma-list` row catches one that does not. To use it, add `value_delimiter(',')` to the clap option and `commaList` appears in the document by itself; the hint for the erased `--providers` spelling and the guides change with it. `pathShape` is not declared, because the example `["product","noun","verb"]` does not fit canon (no product word, noun and verb in two words) and `["noun","verb"]` would have rule 19 refuse a three-word path for good; the longest path is two words and the default advice (`L1.depth`) allows three. A change that adds a path of three words or more declares `pathShape` or takes the advice, and changes the test `atip.claim16.07` with it.

**The proof.** CI runs `atip check --level L2 --contract 1.6 --deep` (the job `atip`, `just atip-deep`; `just atip` runs the interface checks, without `--deep`) with the checker at `atip-check-v0.3.0` and the crate at `atip-crate-v0.3.0`; the fixture's `contractVersion` is `1.6`. `just atip-deep` on the debug build reports `L2 met: 74 MUST passed, 0 MUST failed, 0 MUST unprovided, 8 not applicable, 1 SHOULD advisories` in 5 min 46 s on a loaded machine (the advisory is `L1.one-meaning-values` for `--kind`; `L1.comma-list` is not applicable, since no option declares `commaList`).

### Contributors

**The `atip` crate and the checker move to the tags of contract 1.6.0** (`canon-0-41-atip-1-6`, https://github.com/journeyWorker/atip, commit 9cbc74a). `canon-cli` takes `atip` at the tag `atip-crate-v0.3.0` (`Cargo.lock` pins 9cbc74a), and CI, `just atip-install`, `just atip` and `just atip-deep` use the checker at `atip-check-v0.3.0`. The crate adds the public field `OptionDoc::comma_list` (the four struct literals in canon's tests take `comma_list: false`), `Minor::V1_6` and the new variants of `describe::Error` and `project::Problem`, which canon has no code for.

## 0.40.0 (2026-11-10)

canon 0.40 stores object-store blobs as zstd frames (`<prefix>sha256/<digest>.zst`), lets `canon evidence add --all-scenarios --from-ci` record a batch as a GitHub Actions run and `spec_coverage.require_ci_run` accept only a complete CI record of the code as it stands now, passes only an allow list of `GIT_*` variables to git and fixes the diff and status shape against any gitconfig, and retires four follow-ups (the tombstone corpus, the names `canon migrate` cannot delete, the release-only durability trace, the `canon purge` preview). It is not BREAKING for callers: `--from-ci` is additive and `require_ci_run` is opt-in; the git environment allow list changes a digest only for users with a `GIT_*` variable set or one of the pinned gitconfig keys; the one thing to plan is that a canon 0.39 or older reads a `.zst` blob on the same object-store tier as missing, so upgrade every canon that reads the tier before the first `.zst` is written. 0.40.0 also includes the 0.39.1 launcher fix (the npm launcher execs canon instead of staying resident).

### Added

- **Object-store blobs are zstd frames** (`canon-0-40-object-store-zstd`, scenarios `artifacts.object-zstd.01-14`): a blob that `evidence add`, `review scenario`, `artifacts store` or `artifacts move` uploads to an object-store tier is written at `<prefix>sha256/<digest>.zst`. The object is one zstd frame of the bound bytes (level 19, no dictionary, the content size in the frame header, a content checksum), and the digest in the name and in every record is still the sha256 of the bytes before compression. Without canon, download the object and run `zstd -d <digest>.zst` (`zstd -t` checks it). The object carries the metadata `canon-sha256`, `canon-size` (plain bytes) and the new `canon-stored-size` (the object's bytes).
  - Measured on this repository's 174 blobs (62,647,897 bytes): 8,294,999 bytes at level 19 (7.6x), 10,171,978 at level 3 (6.2x). Level 19's CPU time (Apple M-series, one thread, `zstd -19`): 0.24 s for the largest real blob (789,143 bytes, 106,540 bytes after; 0.01 s at level 3) and 4.1 s for 25 MiB of random bytes (the size limit; 26,215,014 bytes after, 614 more than it had; 0.01 s at level 3). The frame does not record its level, so a lower level later changes no reader.
  - `canon artifacts verify --full` decompresses a `.zst` object while hashing it, in chunks, so memory does not grow with the object, and stops at the `canon-size` the object recorded: a frame that decompresses past it is `Altered`, as is a changed, cut or non-zstd object. A HEAD compares the object's size with `canon-stored-size` (a `.zst`) or `canon-size` (a plain object).
  - `canon artifacts prune` counts a digest held as `.zst` and as a plain object once (its bytes are both objects') and deletes both names; the state a plan reads names the form of each object, so a form that appears after the preview is `PLAN_STALE`.
  - The local `.canon/artifacts/sha256/` is not compressed, by any command: git's delta compression works on plain blobs (the same blobs at zstd level 3 grew the packed repository 1.9 times). A `<digest>.zst` file in that directory is not a blob.
- **`canon evidence add --all-scenarios --from-ci` records the batch as a CI run, every `--report` batch says how many cases each report held, and `spec_coverage.require_ci_run` accepts only a complete CI record of the code as it stands now** (`canon-0-40-ci-evidence`; issue #119). Before, a record said nothing of where its report came from: agents on a loaded machine bound the reports of runs that passed and re-ran the failing files alone, `gate check` stayed clean, and the next whole run of the same commit failed 32 tests. In this repository's ledger 31 of 31 evidence records that bound a `junit.xml` at the repository root were `worktree_dirty: true`: an untracked report changes the code tree.
  - **`--from-ci`** reads the GitHub Actions environment when it is given and never recognises CI by itself: `GITHUB_ACTIONS` (must be `true`), `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT`, `GITHUB_SERVER_URL`, `GITHUB_REPOSITORY`, `GITHUB_SHA`, and `GITHUB_WORKFLOW` and `GITHUB_JOB` when set. It needs `--all-scenarios` and an explicit `--ref` (`EVIDENCE_ARGUMENT_REQUIRED`) and refuses `--rev` and `--verdict` (`EVIDENCE_ARGUMENT_CONFLICT`). Without it a record is as 0.39 wrote it, byte for byte, in CI or not.
  - **The `ci` block** of every record of the batch (one value for the whole batch): `provider` (`github-actions`; a string, so a later provider is readable), `run`, `attempt`, `url` (`<server>/<repository>/actions/runs/<run>/attempts/<attempt>`), `repository`, `sha` (`GITHUB_SHA` as given; it may differ from `evidence_sha`, the commit canon bound, on a pull request run), `workflow` and `job` when set, and `reports`: one entry per `--report` with `path`, `sha256`, `format`, `passed`, `failed` and `skipped`, a report that matched no scenario included. The cases that ran are `passed + failed`; a skipped case did not run. The same batch of the same `GITHUB_RUN_ATTEMPT` is `unchanged`; a re-run (another attempt) writes new records. A review does not look at `ci`: recording the same suite from CI keeps a review current. A record with a `ci` of the wrong shape (`attempt` as a string) is unreadable and reported like any malformed record; a `ci` with one more key is read.
  - **Two refusals, exit 2, nothing written:** `CI_ENV_REQUIRED` (`GITHUB_ACTIONS` is not `true`, or a variable the record needs is empty; the message names each) and `CI_WORKTREE_CONFLICT` (the work tree's code differs from `HEAD`'s, usually a report file `.gitignore` does not hide; write it to a gitignored directory or under `.canon/`, or list it in `code.exclude`). A batch without `--from-ci` still records a dirty work tree, as before.
  - **`data.reports[]`** of `evidence add --all-scenarios` and one output line per report, `<path>: <passed> passed, <failed> failed, <skipped> skipped`, with or without `--from-ci`: a run of one test file is a small number you can read. `meta.schemaVersion` of `evidence add` and `evidence audit` is `1.2` (was `1.1`: `reports`, which only a batch writes).
  - **`spec_coverage.require_ci_run`** (`scope`, default `[shipped]`, `[]` is every scenario; `min_cases`, an integer of 1 or more; `{}` is every default; no key outside `spec_coverage`). For every in-scope scenario with declared evidence, its newest record must be a CI record of the code tree `gate check` computes now, not dirty, from a run of at least `min_cases` cases. One violation per scenario, with its reason in the detail: `no_ci_run` (no `ci`; a person's or an agent's record newer than the CI's counts), `other_code_tree` (`stale-evidence`), `dirty_worktree`, `short_run`, `code_tree_unknown` (git gave no code tree now: the policy never passes unknown), the others `uncovered-cell`. `canon gate check`, the `verifying → shipped` guard and the red flag of `canon status` are one decision, and `--override-reason` does not waive it. A malformed key (an unknown key, `null`, `min_cases: 0`, negative or not an integer, `scope: [done]`) makes `spec_coverage` unusable. `canon context` and `canon status` show `require_ci_run=(scope=… min_cases=…)` and the policy level is `custom`; without the key nothing changes. `ci` is a claim the environment makes, not a proof: it stops a collected report standing in for the suite's run, and it does not stop a person who sets `GITHUB_ACTIONS=true`; the `url` is what a person checks.
  - **The skill `canon-gate`** has the GitHub Actions recipe: JUnit to a gitignored path, `if: always()` for `canon inventory sync` and `canon evidence add … --from-ci …` so a failed run is recorded, then upload `.canon/ledger` and `.canon/artifacts` or commit and push them (a push by `GITHUB_TOKEN` starts no workflow run), with `fetch-depth: 0`. `canon-policy` and `canon-subject` name the key and the guard's check.

### Changed

- **`canon purge` does not offer a commit it would refuse** (`tier.purge-preview.01-03`): when `canon.yaml` declares a tier that cannot attach, the preview (exit 0, same `data`) leads `meta.next` with the tier and the variable to set (`CANON_R2_BUCKET`, the one its `bucket_env` names), or, for a tier that is configured and did not answer, with a reachability check to retry, and gives no `--commit` command; the commit is refused as before (`RETENTION_TIERS_REQUIRED`, or `RETENTION_TIERS_UNAVAILABLE` for an unreachable tier; nothing deleted). Set the value (or drop the tier) and run the preview again.
- **canon's git calls pass only an allow list of `GIT_*` variables, and the diff and status canon reads no longer take their shape from any gitconfig** (`canon-0-40-git-env-allowlist`). 0.39 removed 13 `GIT_*` names, so every other one reached git: `GIT_DIFF_OPTS=-u0`, `GIT_CONFIG_COUNT` with `diff.context=0`, or a home gitconfig with the same value each changed the state digest of a dirty tree's context pack, and `diff.noprefix`, `color.ui=always`, `status.showUntrackedFiles=no` and `diff.ignoreSubmodules=all` changed what canon read (the last one hid a submodule update from the staleness check). Now:
  - Allowed names. Of the `GIT_*` variables in the process environment only 21 reach a git child, each by its exact name: `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM`, `GIT_CONFIG_NOSYSTEM` (they choose the host's gitconfig files, as `HOME` and the XDG variables do) and `GIT_SSH`, `GIT_SSH_COMMAND`, `GIT_SSH_VARIANT`, `GIT_ASKPASS`, `GIT_PROXY_COMMAND`, `GIT_SSL_CAINFO`, `GIT_SSL_CAPATH`, `GIT_SSL_NO_VERIFY`, `GIT_SSL_CERT`, `GIT_SSL_KEY`, `GIT_SSL_CERT_PASSWORD_PROTECTED`, `GIT_SSL_CERT_TYPE`, `GIT_SSL_KEY_TYPE`, `GIT_SSL_VERSION`, `GIT_SSL_CIPHER_LIST`, `GIT_HTTP_PROXY_AUTHMETHOD`, `GIT_HTTP_LOW_SPEED_LIMIT`, `GIT_HTTP_LOW_SPEED_TIME` (a partial clone's fetch of a missing object uses them; they cannot change the bytes of a local answer). Every other `GIT_*` is removed from the child, whatever its value, including a name a later git adds: `GIT_DIFF_OPTS`, `GIT_EXTERNAL_DIFF`, `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>`, `GIT_CONFIG_PARAMETERS`, `GIT_EXEC_PATH`, `GIT_TRACE`, `GIT_TRACE2*`, `GIT_PAGER`, `GIT_EDITOR`, `GIT_AUTHOR_*`, `GIT_COMMITTER_*`, and the 13 of 0.39 (`GIT_DIR`, `GIT_INDEX_FILE`, ...). canon's own `GIT_OPTIONAL_LOCKS`, `GIT_TERMINAL_PROMPT`, `GIT_NO_LAZY_FETCH` and the scratch index variables are set as before. Non-`GIT_` variables (`PATH`, `HOME`, XDG, `SSH_AUTH_SOCK`, `LC_*`) are untouched. Your shell, environment and gitconfig are read and never changed.
  - Shape. The host's gitconfig is not masked (`git add -A` needs your `filter.*`, `core.autocrlf` and `safe.directory`). Instead every call gets `-c color.ui=false -c core.abbrev=auto -c diff.suppressBlankEmpty=false`, and the diff and status of a context pack state, and the changed-name list of the staleness check, get git's default options on the command line (`-U3`, `--src-prefix=a/`, `--dst-prefix=b/`, `--no-color`, `--find-renames`, `-l1000`, `--indent-heuristic`, `--submodule=short`, `-O/dev/null`, `--no-relative`, `--ignore-submodules=none`, `--untracked-files=normal`, ...). `core.autocrlf`, `filter.*`, `.gitattributes`, `core.excludesFile` and the other settings that decide a file's content or the file set are not fixed: they are how you use the repository, and they are part of the code tree id. So a global `core.excludesFile` that differs between hosts can make the code tree of a work tree (the dirty verdict, an evidence record's `code_tree`) differ per host; a committed tree is not affected.
  - Nothing changes for a user with no such variable or setting: the digest, the code tree and the staleness verdict are the 0.39 values. A context pack made on a dirty tree that a variable or a setting had changed has a different id once, on the same tree: make it again.
  - A shell that fails now: a CI that gave `safe.directory` through `GIT_CONFIG_COUNT` or `GIT_CONFIG_PARAMETERS` gets `COMMIT_REQUIRED` on a checkout owned by another user, with git's "dubious ownership" in the message. Put the same value in a gitconfig file (the one `GIT_CONFIG_GLOBAL` names works). A `GIT_EXEC_PATH` that chose another git build is ignored: canon uses the helpers of the `git` on `PATH`.
  - No new option, error code or environment variable.
- **Upgrade every canon that reads the tier before the first `.zst` is written.** A canon 0.39 or older does not look for `.zst`: its `gate check` and `artifacts verify` read such a blob as missing (a violation, never a pass) and its `prune` does not list the object, so it deletes nothing of it. There is no setting that keeps writing plain objects.
- A plain object an older canon wrote at `<prefix>sha256/<digest>` stays valid: reads take `.zst` first and the plain name second, a digest that has either is not uploaded again, and `canon` writes no plain object any more. No command recompresses an existing plain object.
- The key `canon artifacts` prints for an object of the tier is the `.zst` key; `ObjectBlobStore::key` returns it (`raw_key` is the plain name, `dir_key` the directory), and `list_objects` lists each digest with the size of each form.

### Fixed

- **A scenario whose last feature file was deleted is not judged `stale-evidence`** (`canon-0-40-retire-followups`, scenarios `gate.tombstone-corpus.01-02`). `canon inventory sync` writes a tombstone for a scenario no feature file declares, and the gate now reads the tombstone itself: in a repository whose last `.feature` file was deleted, the old evidence of the deleted scenarios is neither `stale-evidence` nor counted in `staleness_unresolvable`, where 0.39 could not tell the empty list from "no corpus read". The same holds before the sync, where `gate check` refreshes the index in memory. The tombstone lives in the gitignored scenario index, so a fresh clone has none and is judged as in 0.39. A repository whose scenarios are not read (the kind routed off the git tier, no index) is judged as before.
- **`canon migrate` names the retired key it cannot delete** (`tier.retired-keys.01-02`): the `CONFIG_INVALID` refusal says `routing.session` (and the line, for an anchor, an alias or a tag) instead of only the two kind names; keys it could delete are not listed. Exit code, code and the unchanged file are as before.
- **The durability trace is debug-only** (`tier.durability-release.01-02`): the `canon_store::atomic::trace` module and its `Event` type exist in debug builds only, and a release build of `write_atomic` and the artifact store no longer copies a path for each trace call, as the 0.39 write-durability brief said.

## 0.39.1 (2026-11-09)

Patch release: the npm launcher execs canon instead of staying resident beside it.

### Fixed

- **The npm launcher no longer stays resident beside canon.** On macOS and Linux with Node 26.1 or later (or Bun 1.4, which reports Node 26.3), `@journeykit/canon` replaces its own process with the native binary (`process.execve`): a long-running command such as `canon dashboard` keeps no node process (~39 MB) beside it, its pid is the one the caller started, and signals reach canon directly; a signal death is now the caller's own, which a shell still reads as 128+n. Earlier versions are left out because a failed exec aborts them instead of throwing (nodejs/node#62878). On Windows and older Node the launcher runs the binary as a child and passes its exit status on, as before. Binary resolution, the workspace build's priority and `CANON_SKILLS_SOURCE` are unchanged.

## 0.39.0 (2026-11-08)

canon drops `canon ingest sessions` and the record kinds `session` and `event` (twelve record kinds remain), sends every git call through one path (the shell's git environment is ignored, a file name is read as it is, a deadline and an output limit apply), makes a directory or a glob declared as a surface go stale like a file, creates a new `.canon/hot.db` readable by its owner only, writes a record file to disk with its name before the command returns, judges a `context-pack add` text by six secret shapes, and makes `canon artifacts prune` delete the stale temp files of a killed blob write. It is BREAKING for callers: the `### Breaking` tables below name every command, key and column that moved.

### Breaking

**`canon ingest sessions` is removed** (`canon-0-39-session-ingest-removal`, scenarios `ingest.sessions.01-16` retired with their `.feature` file; `ingest.sessions.16` is now `ingest.plans.14`): there is no replacement command. canon is the workflow from intent to evidence and gate; reading another product's transcript files (omp/pi, Claude Code, Codex, Hermes) is not part of it.
- `canon ingest sessions`, with or without options, is refused as an unknown subcommand: `UNKNOWN_COMMAND`, exit 2, `expected` `plans` and `records`. The removed-spelling table gets no row, as there is no name to point to.
- `canon selftest --suite session-ingest` is refused as a value outside the closed set of `--suite` (exit 2); a run with no `--suite` runs the other suites.
- `canon-ingest` keeps the plan dialects, `brief`, `markdown`, `task_rows`, the record adapters of `ingest records`, `verdict` and `scanner`, and drops the transcript adapters, their normalization, registry and tests (8,479 lines with `canon-cli`'s collector). The dependencies only they used (`simd-json`, `ulid`, `rusqlite`) leave its manifest. `content_digest` (12 hex characters; it names the plan cursor files `.canon/ingest/cursors/plan-<dialect>-<digest>.json` and is part of every `regime_key`) moved to `canon_ingest::digest` byte for byte, pinned by fixed vectors; `persist_idempotent`, which `canon dispatch begin` and `end` write their `Run` with, moved to `crate::tiers`.
- A `canon.yaml` still holding an `ingest:` section runs as before: nothing reads it, and `migrate` does not remove it.
- Token and cost reports lose their data source; there is no other one.

| removed | 0.38 | 0.39 |
|---|---|---|
| `canon ingest sessions` | wrote `session`, `run` and `event` records from agent transcripts | refused: `UNKNOWN_COMMAND`, exit 2; no replacement |
| `CANON_INGEST_CLAUDE_SESSIONS_DIR` | an extra directory `ingest sessions` scanned for Claude Code | not read |
| `CANON_INGEST_OMP_SESSIONS_DIR` | an extra directory `ingest sessions` scanned for omp | not read |
| `ingest.sources.<id>.roots` in `canon.yaml` | the scan roots of one adapter | not read; no error, no warning |
| `ingest.sessions.privacy` in `canon.yaml` | `capture_user_directives` and `max_directive_chars` | not read; no error, no warning |
| `selftest --suite session-ingest` | the transcript adapters' self test | refused (exit 2); the suite is gone |
| skill `canon-session-ingest` | the guide to `ingest sessions` | not in the bundle: `skills install` removes the installed file that still equals its lock entry and keeps (`kept:`) one you edited; `skills check` on a repository not yet updated names it as an orphan, exit 1 |
| page Data & Privacy (`/privacy/`, `/ko/privacy/`) | what `ingest sessions` captured and how | deleted |

Session, run and event records already stored, and `.canon/ingest/cursors/omp.json` and `codex.json`, are not read or deleted by canon; delete them by hand if you wish. The stored `session` and `event` rows are the exception: `canon purge` still deletes them in this release (see the next entry).

**The record kinds `session` and `event` are removed** (`canon-0-39-session-kinds-removal`): canon has twelve record kinds, not fourteen. With nothing left to write them, the two kinds, their schemas and fixtures, the routing and aging keys that named them, and the marts, report section and dashboard panel built on them are gone. `Run`, `SessionId`, `Run.session_id` and the actor's `session_id` stay. Cost and token reports lose their data source and have no replacement.

- **`canon.yaml`.** `routing.session`, `routing.event` and `aging.event` are still read, with the warning `RETIRED_KIND_KEYS` that names each key found and puts `canon migrate --json` first in `meta.next` (the read commands `status`, `gate check` and `context`, and `init --check`, raise it). The values are neither read nor checked, nothing is routed by them, and no write command is refused: a repository holding only these keys is not a 0.29 layout. Any other unknown kind name is still a configuration error, and its list of kinds has twelve names.
- **`canon migrate`** previews the lines it will delete by line number, applies with `--commit --plan-digest`, and undoes with `--revert`, as it did for the 0.30 `evidence_record` rewrite. The result is the old document without those keys; an anchor or a flow mapping that cannot be removed by line is refused and left as it is, with a message to delete it by hand. A section left empty becomes an empty mapping. A repository without the keys skips the step, and a second run has an empty plan. `migrate` does not touch stored rows or files, and its 0.29 layout rename skips `kind=session/` and `kind=event/`.
- **`canon purge --kind session|event`** is kept for this one release so stored rows can be deleted: preview, plan digest, commit, audit line and partial-delete report are those of the other kinds. `--kind` is closed over `run`, `trajectory`, `session` and `event`, and the help says the last two are retired and leave next release. The retired kinds read no routing: they look in every tier under `tiers:` (hot sqlite and Postgres, R2 objects, `kind=session/` and `kind=event/` directories of a git tier, whose working-tree files are deleted and stay in git history). **Delete the stored rows in this release:** after it `--kind session|event` is a closed-value refusal and the only way left is direct access to the database.
- **`canon query`, `export` and `search` with `--kind session|event`** are refused with `USAGE` (exit 2, `field` `--kind`, `expected` the twelve kinds); the message says the two kinds were removed in 0.39 and the hint names `canon purge --kind session`. No alias takes their place and no read shows a stored row. `mart_records_by_kind` still counts rows as stored, so leftover rows show there until purged. `canon search` builds no session or event node; `session_id` stays an attribute without an edge.
- **Git tier.** A `kind=session/` or `kind=event/` directory is an unknown namespace: not read, not an error, files untouched (`status`, `gate check`, `ledger compact` and `inventory sync` do not fail on it). The report's source digest hashes any `kind=` directory that is not a core kind, so a repository holding one of them sees the digest change once.
- **`canon init`** routes `task`, `handoff` and `run` to the hot tier and writes no `session` or `event` line; an existing repository is not touched.
- **Schemas.** `session.schema.json`, `event.schema.json` and the well-formed fixtures `session.json` and `event.json` are deleted. Every `--kind` enumeration in `canon schema`, `canon context`, the command documents and the CEL kind set has twelve values, and `JOIN_SPINE.md` drops the session/cost lines of `session_id` and the `run_id ↔ events` and `handoff ↔ session` rows.
- **Marts and report.** The report has nine marts, not ten, and the snapshot loses `mart_session_costs.parquet` (the manifest lists the other nine). `## Session costs` is gone from `REPORT.md`; the `## Run observability` text and table name the columns left. A `REPORT.md` built by 0.38 makes `canon report check` exit 1 until `canon report build` writes it again. The dashboard has no session-costs panel and loads a snapshot that lacks the table.
- **`mart_run_observability`** reads the `Run` record alone: `project_key` is the Run's own, so an old Run stored without it reads `project_key_unknown` (a session record used to fill it).

| removed | 0.38 | 0.39 |
|---|---|---|
| record kinds | 14: `session` and `event` among them | 12; `Run` and `session_id` stay |
| `routing.session`, `routing.event`, `aging.event` in `canon.yaml` | routed and aged the two kinds | read with the warning `RETIRED_KIND_KEYS`; `canon migrate` deletes the lines (preview by line number, `--commit --plan-digest`, `--revert`) |
| `canon purge --kind session\|event` | deleted the rows of a routed kind | kept for this release, over every configured tier; refused as a closed value after it |
| `canon query\|export\|search --kind session\|event` | read the rows | `USAGE`, exit 2, `expected` the twelve kinds; no replacement read |
| `mart_session_costs`, `mart_session_run_handoff` | cost, token and session-to-run marts | removed |
| `mart_run_observability` columns `event_count`, `token_event_count`, `directive_event_count`, `cost_source_count`, `total_cost`, `total_tokens`, `first_event_at`, `last_event_at`, `event_times_unknown`, `cost_unknown` | present | removed; `project_key` from the Run only |
| report and snapshot marts | 10, with `mart_session_costs.parquet` | 9, no `mart_session_costs.parquet` |
| `REPORT.md` section `## Session costs` | the cost and token table | removed; a 0.38 `REPORT.md` fails `canon report check` (exit 1) until `canon report build` |
| dashboard panel Session Costs | rendered `mart_session_costs` | removed; its pinned fixture and generator row too |
| `session.schema.json`, `event.schema.json` and their well-formed fixtures | shipped | deleted; every JSON `--kind` enumeration has 12 values |
| `kind=session/` and `kind=event/` in a git tier | read | an unknown namespace, never read; the source digest changes once for a repository that has one |

**Moving off the two kinds.** Run `canon migrate` and commit the plan it previews: the `routing.session`, `routing.event` and `aging.event` lines go and the warning stops. Then delete the rows you stored with `canon purge --kind session --before <date>` and `canon purge --kind event --before <date>` (preview first, then `--commit --plan-digest`), in this release. Nothing else reads them, and nothing replaces the cost and token reports built on them.

### Added

- **`canon gate check` and `canon status` count the cells whose base commit git could not read** (`canon-0-39-staleness-scope`): the cells of passing evidence that reach git (their code tree is not the current one) and whose base commit is not in the repository (`base_missing`: a shallow clone, a pruned commit), is not an ancestor of HEAD (`base_not_ancestor`; judged from `<base>..HEAD` as before), or could not be asked of git (`git_unavailable`: no `git`, past its deadline). `canon gate check` prints one `staleness_unresolvable` advisory (`data.advisories[]`, not failing the gate) with the total, the cells of each reason and the first three subjects, and in a shallow clone tells you to run `git fetch --unshallow`; with no such cell it prints nothing. `canon status` says the same sentence as one `STALENESS_UNRESOLVABLE` warning; its `data` is unchanged.
- **`SURFACE_REF_UNMATCHED`**, a warning of `canon evidence add`: a `--surface-ref` value that is not `effect:...` and matches no file of the work tree (tracked files that are still there, and untracked files `.gitignore` does not hide) is recorded as given and named in `meta.warnings`; the exit status is 0. Nothing is said when git cannot list the files. `../x` is still refused as `USAGE`.
- **`canon artifacts prune` deletes the stale temp files a killed blob write left, and `canon artifacts verify` counts them** (`canon-0-39-prune-temps`; issue #138, the gap after the GC item). A blob write stages `.canon/artifacts/sha256/.tmp-<sha256>-<pid>-<nanos>` and renames it when it is complete; a write killed in between (SIGKILL, a power cut) left the file and nothing removed it. In the repro, a 24,000,000-byte report added with `evidence add --promote` and killed left a 14,548,992-byte `.tmp-…` that was still there 20 seconds later, `artifacts verify --full` answered exit 0 and `problems 0`, and the directory is tracked by git, so `git add -A` committed it. 0.38's `artifacts prune` did not see it either: the list of blobs skips `.tmp-` names.
  - **What is a stale temp file.** A regular file named exactly `.tmp-<64 hex>-<digits>-<digits>` whose modification time is more than five minutes before now. The five minutes is a constant, not an option: it covers a writer that does not take the artifact-store lock (an older canon), whose live write keeps updating the file's time. A younger file, a file stamped in the future, a symlink, a directory and any other name (`.tmp-notes`, `.tmp-x`) are never listed and never touched. The process number in the name is not consulted: it may belong to another host.
  - **The preview** lists them in `data.staleTemps` (`files` and `bytes` over the whole, `items` the first 50 names with their bytes, and `gitNote`), apart from `data.blobs`; in an object-store tier repo they are counted by the same rule and stay out of the tier's objects and of `irreversible`. A repo with temp files and no blob to delete is not "nothing to delete": the preview leads `meta.next` with the `--commit` command, and only a repo with neither offers none.
  - **The commit** deletes exactly the temp files of the plan. They are part of the plan digest, so a temp file removed, added, or aged past the floor since the preview is `PLAN_STALE` (exit 2) and nothing is deleted. Under the artifact-store lock each file is checked again (a regular file, still older than five minutes) and one that is gone or changed is skipped, not counted and not an error; no other old temp file is looked for. A store directory that cannot be written is refused before anything is deleted, a delete that fails stops the run like a blob's (`ARTIFACTS_PRUNE_INCOMPLETE` after some were deleted, `WRITE_FAILED` before), and `data.deleted.staleTemps` (`files`, `bytes`) says what went, apart from the blob counts.
  - **`artifacts verify`** takes no lock and deletes nothing: it counts the same stale temp files, prints one line with their number, bytes and `canon artifacts prune` when there are any, and `data.staleTemps` always has `files` and `bytes` (`0` when there are none). Its exit and `problems` follow the bound files alone: a temp file is no bound file's problem. A store directory it cannot read leaves the count unknown: the line says so and `data.staleTemps` has `unreadable` and no `files`, never a zero.
  - **Git.** A temp file is no finished blob, so deleting one changes no record. One that was already committed is a tracked file: take it out of the commit (`git rm`, then commit); `staleTemps.gitNote` and the commit's output say so, and the blob note about git history stays about blobs. The skill guides (`canon`, `canon-gate`, `canon-storage`, the orchestrator's) and the commands' help say the same.
  - `meta.schemaVersion` of `artifacts prune` is `1.3` (was `1.2`: `staleTemps`, `deleted.staleTemps`) and of `artifacts verify` is `1.1` (was `1.0`: `staleTemps`). The debug-only `CANON_TEST_STOP_AT` step `artifacts-prune-temp-after-delete` stops a commit after its first temp file.

### Changed

- **Every git call canon makes goes through one path: it ignores the shell's git environment, reads a file name as it is, and ends within a deadline and an output limit** (`canon-0-39-git-boundary`). Before, canon started git from 19 places; none had a time or output limit, and only the code tree's temporary index set the environment, so `GIT_DIR=<other>/.git` (with `GIT_WORK_TREE`) made `canon evidence add` record the other repository's HEAD, `GIT_INDEX_FILE` changed the state digest of a context pack, a file named `é.rs` was never reported changed because git writes `"\303\251.rs"`, and a `git` that sleeps held `canon gate check` forever. Now `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_COMMON_DIR`, `GIT_NAMESPACE`, `GIT_CEILING_DIRECTORIES`, `GIT_PREFIX` and the four pathspec variables are removed from the environment of every git call (`HOME`, `PATH`, `SSH_AUTH_SOCK` and the XDG variables stay), `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`, `core.quotepath=false`, `core.fsmonitor=false`, no pager and a closed stdin are fixed, and a call ends within 300 seconds (a constant: a release build has no variable for it) and 8 MiB of stdout and of stderr (64 MiB for a call that lists a whole tree: the code tree's files and the index list of `migrate`). A call past either has its git process killed, its partial output dropped, and says the git command and the limit. No option and no error code is new; what canon asks git and how it reads the answer are as before.
  - **A repository chosen by an environment variable is no longer followed.** `canon` uses the `.git` of `--repo`. A directory that is no git work tree is `COMMIT_REQUIRED` whatever `GIT_DIR` says.
  - **A name with a non-ASCII character, a quote or a space is the string the surface declares.** The changed-file lists of the staleness check and of the risk approval are read NUL-terminated and not cut: a surface `é.rs`, `a"b.rs` or `with space.rs` goes `stale-evidence` when the file changes, and the surface of an approval payload is that name. A name that is not UTF-8 is as before: the staleness query has no answer (the evidence is not called stale), and the risk approval closes as an unknown analysis.
  - **When to approve again.** A risk approval recorded up to 0.38 for a commit that changed a file with such a name signed the name as git quoted it, so its surface list differs from the one `canon evidence approval-payload` now gives: approve again (`canon evidence approval-payload`, sign, `canon evidence add`) for those commits. An approval for a commit whose names are all ASCII without a quote or a space is unchanged.
  - **Past the deadline or the limit.** The code tree and the binding of a commit (`evidence add` and every other command that binds a record to a commit) are refused as `COMMIT_REQUIRED` and write nothing; a context pack is `CONTEXT_GIT_REQUIRED`, and so is a tracked change whose diff is over 8 MiB (commit it and the pack is made); a staleness query is unanswered and the rest of that run's staleness queries are skipped; the risk approval closes as an unknown analysis and asks no other commit; any other call answers as it did for a git failure.
  - **A new call that starts git by itself is rejected.** `scripts/check_git_boundary.py` (in `just lint` and the CI clippy job) lists the file and line of a `Command::new("git")` in `crates/*/src` outside `canon_store::git`, test modules included; the rule is in `docs/design/rust-coding-rules.md`. The session ingest's own git call is out of this change.
- **A directory or a glob declared as the surface of evidence goes stale like a file does, and a cell whose base commit git cannot read is counted** (`canon-0-39-staleness-scope`). Before, `--surface-ref src/`, `src`, `src/**` and `src/*.rs` were saved without a word, and editing a file under them left `canon gate check` clean; a base commit the repository did not have (a shallow clone, a commit `git gc` pruned) skipped the check without a trace. Now:
  - **The new matching rule.** A `--surface-ref` that is not `effect:...` is a path pattern read from the repository root, with the glob of `code.exclude`: `*` and `?` do not cross `/`, `**` does, a directory name matches everything below it, and a trailing `/` is dropped (`src/` is `src`). It matches a path that changed since the evidence's commit (a renamed file counts as its old and its new path); a value identical to the path matches it too, and `effect:` is never compared with paths. Unlike a `code.exclude` pattern, a name with no `/` is the file at the root: `Cargo.toml` stays the root manifest and does not go stale when `crates/x/Cargo.toml` changes. A `?` still counts one byte. The reason names the declarations that matched and the paths they matched, the first three of each and how many.
  - **What the gate asks for more.** Evidence that declares a directory or a glob is `stale-evidence` as soon as a file under it changes and is committed; a ledger that already holds such a value turns stale where it was clean (`src/*.rs` stays clean for `src/x/b.rs`; the exact file and `effect:` answer as 0.38 did). One matcher (`canon_model::path_glob`) now reads `code.exclude`, the policy's `code_scopes` and the surface refs, in time proportional to the pattern times the path (the recursion per `*` is gone, so a pattern of twenty stars cannot stall); `code.exclude` and `code_scopes` read what they read before, except that a trailing `/` of a pattern is dropped: `docs/` now excludes `docs`, where it matched nothing, and a repository whose `code.exclude` holds such a value has another code tree and its recorded trees differ once.
  - **What stays as it was.** The `paths` of a risk tier keep their reading (`*` crosses `/`): changing it would change the meaning of a policy a human approved, so it is brought into line in the next release that breaks compatibility. Verdicts and exit statuses of cells whose base commit cannot be read are unchanged. `canon status` asks git two questions more for each distinct base commit.
- **A new `.canon/hot.db` is created readable and writable by its owner only (0600)** (`canon-0-39-write-durability`). The file used to take the default umask, so a work tree shared between users let others read it. The file is created 0600 before SQLite opens it, and SQLite makes the `-wal` and `-shm` beside it with the main file's mode, so all three are 0600. A `hot.db` that already exists is left as it is (no `chmod` on open, so a command that only reads changes no metadata): to narrow one, run `chmod 600 .canon/hot.db` and the same for `.canon/hot.db-wal` and `.canon/hot.db-shm`. `.canon/` itself, the ledger records and the temp files `write_atomic` makes keep their modes. Unix only: Windows creates the file as before.
- **`canon context-pack add` judges a text by six secret shapes, not nine substrings** (`canon-0-39-secret-scan`). 0.38 looked for `-----begin `, `akia`, `ghp_`, `github_pat_`, `sk-`, `api_key=`, `apikey=`, `access_token=` and `secret_key=` in the lower-cased text, as parts of words. The scanner is now `canon_model::secret_scan::scan` (a hand-written scanner, no new dependency; it returns the byte range and the rule of each secret, in start order, and does not redact). Matching is case-sensitive (only the key names ignore case). The rules: an AWS access key id (a left boundary, `AKIA`, 16 upper-case letters or digits, a right boundary), a GitHub token (`ghp_` and 36 or more letters or digits), a GitHub fine-grained token (`github_pat_` and 22 or more letters, digits or `_`), an API secret key (`sk-` and 20 or more letters, digits, `_` or `-` with at least one digit, which keeps the `sk-proj-…` form), a private key (a `-----BEGIN …PRIVATE KEY…-----` header line of at most 80 bytes, `RSA`, `OPENSSH`, `ENCRYPTED` and `PGP … BLOCK` included) and a value after a key name (`api_key`, `apikey`, `access_token` or `secret_key`, any case, an `=` or a quoted `:`, and 8 or more of `A-Za-z0-9._~+/=-` that are not all upper case). A left boundary is no byte before or a byte that is not a letter, a digit or `_`. The same function judges a file and the title and the text of an injected guidance, each as written (0.38 scanned the guidance as its JSON, whose `\n` and `\"` change what a boundary and a quote are).
  - **What is refused now, and what is not.** Now refused that 0.38 let through: an assignment with blanks (`api_key = "abcd1234"`) and a pair with a quoted value after a `:`, JSON included (`{"access_token": "abcd1234"}`), because 0.38 only matched `api_key=` with no blank and no quote between the name and the `=`. No longer refused: a word that holds a prefix (`risk-high`, `task-list`, `disk-usage`, `mask-all`, `Akiashi`), a short `sk-` word (`sk-live-123456`, `sk-documentation-for-onboarding-flow`), a short key value (`api_key=abc`), a bare `ghp_` or `github_pat_`, `-----BEGIN CERTIFICATE-----`, `-----BEGIN PUBLIC KEY-----`, and a placeholder (`api_key=<your key>`, `${API_KEY}`, `YOUR_API_KEY`, `api_key: string`, `max_api_key_len = 4`). A key value without a quote after a `:` (YAML) is not read, and that miss is known. Of the 176 `.md` files under `canon/`, `docs/` and `.canon/` 26 were refused; none is now.
  - **A refusal names the file, the line and the rule**: `selected context input contains plaintext secret material: <file> (line <N>, <rule>)`, where the rule is `aws-access-key-id`, `github-token`, `github-fine-grained-token`, `api-secret-key`, `private-key` or `named-value`, and an injected guidance stands as `injected guidance <strategyId>`. The value is never in the message. The code `CONTEXT_INPUT_INVALID`, the reason `SECRET`, exit 2, the hint and the code table are as in 0.38; nothing is stored.
  - **The pack id of the same input changed.** The pack holds the repository's `stateDigest`, and the digest of a repository that has changes lost one trailing NUL (the status entries each end in one NUL now, where 0.38 added a second one). A pack made by 0.38 is verified from its stored bytes, so `context-pack verify` and `show` answer as they did; a new pack of the same inputs has another id, and a clean repository's pack has the id its new `stateDigest` gives it. No path reads the old computation.

### Fixed

- **A record file written by canon is on disk, name included, when the command returns** (`canon-0-39-write-durability`; D7, D8, D11 and D16 of the vendor audit). `canon_store::write_atomic` synced the temp file and renamed it, and nothing synced the directory the `rename` wrote into, so after a power loss a command that had returned success could have lost its record. It now syncs the parent directory after the `rename` (directory fsync). A failure of that sync is an error that names the directory, never a warning: by then the path holds the new bytes but they are not known to be on disk, and every caller treats it like any other failed write (the git tier's batch write already deletes what it wrote and fails). A filesystem that refuses a directory fsync (some network and FUSE mounts) now fails writes where it used to pass them; that is chosen. The first record in a directory that did not exist is still not covered, since the new directory's own entry is not synced; every later write into it is.
  - The artifact blobs get the same: `publish_paths` (`evidence add --artifact`, `artifacts store`) syncs the store directory once after the renames when it placed at least one blob, and a failed sync takes the blobs it placed back and fails with the index of the last one. A call that placed nothing syncs nothing. The blob contents were synced before and still are.
  - There is one write path. The four private temp-file-and-rename copies are gone: `canon migrate` rewriting `canon.yaml` (with its fixed temp name `.canon.yaml.canon-migrate.tmp`), the legacy migration's files, the brief migration's files (`*.canon-tmp`) and the strategy activation file (`*.md.activation`, in `canon-learn`, which now depends on `canon-store` directly; it was already in the build through `canon-gate`) all call `write_atomic` and so have the sync the copies lacked. Their error messages are unchanged apart from naming the final path, and a missing parent directory is now created for the legacy migration, as for the others.
  - An access audit line (`query`, `export`, `purge`) leaves in one write (a single `write` call), its newline included. It was two (the JSON, then the newline), and a process that died between them left the next line glued onto the previous one, so a reader that parses line by line lost both. A line already cut short in an existing `.canon/audit/access.jsonl` is not repaired.
  - `SqliteTier::rekey` (what `canon migrate --commit` uses on a sqlite hot tier) starts with `BEGIN IMMEDIATE`. It began with a plain `BEGIN` and read before it wrote, and when another process committed between its first `SELECT` and its first write SQLite failed it at once with `database is locked`, the 5 second busy timeout notwithstanding. Another writer now waits for the lock instead (and still fails with `StoreError::Sql` if it holds it for the whole timeout). `write_rows` is unchanged: its first statement is an `INSERT`.
  - Unix only, all of the above: Windows cannot open a directory with `File::open`, so there the write is the file sync and the `rename` as before, and nothing about Windows changed. Cost: one more directory sync per record written, which on macOS (where `sync_all` is `F_FULLFSYNC`) roughly doubled the time of a loop of writes: 200 records of 600 bytes written one after another into a fresh directory on an external volume took 2.7 to 3.7 seconds before (median 3.2 s, 16 ms a record) and 5.6 to 7.9 seconds after (median 6.5 s, 33 ms a record), five alternating rounds on an arm64 Mac with other builds running. A run of 1,000 records on the same disk while it was loaded was too noisy to read (45 to 126 s before, 37 to 368 s after) and is not used. A batch of 1,000 records therefore costs on the order of 15 more seconds of sync time on that disk; collecting the syncs into one per batch is left to a later change if that is too much.
- **A text of plain words is a pack, and a clean repository's pack says `dirty: false`** (`canon-0-39-secret-scan`). A file with one line of `risk-high`, `task-list`, `disk-usage`, `mask-all` or `Akiashi` was refused with `CONTEXT_INPUT_INVALID` though it held no secret; the rules above stop that. The pack also recorded `dirty: true` for a repository with no change, because `git status -z` with the pack stores left out was one NUL byte, not nothing, so the branch for a clean repository (`stateDigest` of `clean`) was never taken. An empty status entry is dropped now: with no entry and no `git diff HEAD`, `dirty` is false and `stateDigest` is the digest of `clean`; the files a pack leaves under `.canon/context-packs/` do not make the repository dirty, and a change outside the pack stores does.
- **The old evidence of a scenario whose feature file was deleted is no longer `stale-evidence`** (`canon-0-39-session-ingest-removal`, `ingest.removal.16`). `canon gate check` judged the green evidence of every scenario cell, including a scenario that `canon inventory sync` had dropped from the corpus, so once more commits than `max_commits_behind` had passed it named the retired `ingest.sessions.*` scenarios as stale (and counted them in the `staleness_unresolvable` advisory of a shallow clone). A scenario cell whose scenario is not among the declared scenarios is skipped now, as every other check starts from the declared ones; a corpus with no scenario at all (the scenario kind routed off the git tier) is not read, so nothing is judged absent from it, and a record with no `project_id` is judged as before. A scenario declared again is judged again.

## 0.38.0 (2026-11-07)

canon takes the harnesses with a repeatable `--harness` and `--no-harness` (and refuses `--providers`), names every operand and option value for what it is and declares `x-canon.roles: "all"` for a command all four roles use, refuses a leap second and names the date or time that does not exist, gives a scenario area or surface the code paths its evidence is about (`code_scopes` in the policy, #130; a scope an agent widens holds the policy approval), records the role that closes a finding (only a reviewer closes one `rejected` or `deferred`), adds `canon artifacts prune` (#138, part), and makes two tests deterministic. It is BREAKING for callers: the `### Breaking` tables below name every spelling, value and code that moved.

### Breaking

**Only a reviewer closes a finding `rejected` or `deferred`** (`canon-0-38-finding-closer`, scenarios `finding.closer.01-12`): `canon finding close --disposition rejected` and `--disposition deferred` are refused with `FINDING_ROLE_DENIED` (exit 2, not retryable) when the call declares a role other than `reviewer` with `--as` or `CANON_ROLE` (`planner`, `implementer`, `orchestrator`, or any other). Nothing is written: the finding stays open and an open blocker keeps blocking the gate. `--disposition fixed` is closed by every role and by a call that declares none; a call that declares no role is not refused (canon's roles are guidance, and a person's shell is not told apart from an agent that declared nothing). `--role` on `finding close` now has to name the declared role: a different one is refused with `FINDING_ARGUMENT_INVALID` (field `--role`); with no declared role, `--role` is the role of the call.

**The harnesses are chosen with a repeatable `--harness` and the switch `--no-harness`, and `--providers` is refused** (`canon-0-38-provider-option`, scenarios `atip.provideroption.01-15`; the ATIP author's request in #141; atip/1 spec 4.2.2 and 10.5, Annex S1 items 4 and 7): `init`, `skills install`, `skills check` and `skills doctor` took the harnesses (named providers until now) as one comma-joined string, `--providers claude,omp`, whose four names and comma rule lived in a pattern. ATIP declares a list of fixed names as an enumeration given once for each value, so the option is now `--harness <NAME>` (repeatable; it is not `--provider`, because `dispatch begin --provider <NAME>` already means the model provider of a run, one free-text name, and one name with two meanings fails Annex S1 item 4 (`L1.one-meaning`); `dispatch begin --provider` is unchanged, and canon already calls omp, codex and claude harnesses in `--reviewer-harness`; `claude`, `codex`, `omp`, `pi`, in `possibleValues`), none is the switch `--no-harness`, and `--providers` is gone (no alias). A caller that passes `--providers` (a script, a CI step, an agent guide) is refused and must be changed; find them with `grep -rn -e '--providers'` and look for a `"providers"` key in `--input` documents.

- `--harness` is given once for each name, in any order; a name twice is taken once, and the config, the install lock and the exit are those 0.37 gave for the same selection (names are written in name order). A name that is not one of the four (`Claude`, `claude `, `gemini`) is refused at the argument stage with `USAGE`, exit 2, nothing written: `field` is `--harness`, `expected` the four names, `suggestions` a near one. 0.37 refused it with `INIT_ARGUMENT_INVALID` (`init`) or `SKILLS_ARGUMENT_INVALID` (the three `skills` commands) naming `--providers`.
- `--no-harness` is what `--providers none` was: an empty list in `canon.yaml`, nothing installed, and in `skills check` and `skills doctor` an empty selection. With `--harness` it is refused (`USAGE` naming both options), and `init` refuses either beside `--check`. `none` is no name: `--harness none` is refused like any unknown name.
- `--input` takes `"harness": ["claude", "omp"]` and `"noHarness": true`; `"harness": []` is refused as before (leave the key out), `"harness": ["none"]` is an unknown name, and `"providers"` is an unknown key (`INPUT_INVALID`, `reason` `UNKNOWN_KEY`; `expected` lists the keys the command takes, `harness` and `noHarness` among them, and no key is near enough to be suggested). A flag and a key that disagree are `INPUT_CONFLICT`.
- `--providers` is refused whatever its value, with `USAGE` (exit 2, `field` `--providers`, nothing written). When the value is a list 0.37 took, the hint is the typed line with the options corrected, which runs as it stands (`canon init --harness claude --harness omp --json`, or `--no-harness` for `none`); when it was not, the hint names `--harness` and `--no-harness` only. The spelling is a row of the removed-spellings table (`canon schema --json`, `removed`, since `0.38.0`).
- The code table loses what only this option raised: the reason `SKILLS_ARGUMENT_INVALID` of `INIT_INCOMPLETE` (an `init` installs for names it has chosen itself) and the harnesses in the meaning of `INIT_ARGUMENT_INVALID`, which is the `--language` now. `SKILLS_ARGUMENT_INVALID` stays for the one condition that is left, an install lock that names a provider canon does not know. A provider that `skills.providers` of `canon.yaml` names and canon does not know is still `CONFIG_INVALID` with the reason `SKILLS`.
- `canon schema` declares the same enumeration in the four commands, and the guides, the help, the messages `init` prints and the generated documents say the new spelling. `tests/atip/option_forms_0_36.json` and `white_space_0_36.json` keep what 0.36.0 took of `--providers` as a record (`supersededBy038`, `changedBy038`); the rows 0.37's table has for `--providers` stay in that release's notes as history.

| old spelling | 0.37 | 0.38 | move |
|---|---|---|---|
| `--providers claude,omp` | `init` records `providers: [claude, omp]`; the three `skills` commands select them (a name not exact was refused with `INIT_ARGUMENT_INVALID` or `SKILLS_ARGUMENT_INVALID`) | refused with `USAGE` (field `--providers`, exit 2); the hint is the corrected line; nothing is written | one `--harness` for each name: `--harness claude --harness omp`; every other option stays as it was |
| `--providers none` | an empty list: `init` and `skills install` record `providers: []` and install nothing, `skills check` and `skills doctor` select nothing | refused with `USAGE` (field `--providers`, exit 2); the hint is the line with `--no-harness`; nothing is written | the switch `--no-harness` |
| `"providers": "claude,omp"` in an `--input` document | the key took the same string, and `"providers": "none"` took none | refused with `INPUT_INVALID` (exit 2, field `/providers`, an unknown key); nothing is recorded | an array and a boolean: `"harness": ["claude", "omp"]`, and for none `"noHarness": true` |

**An id operand is named for what it is, the id options for the id they take, and a command all four roles use says `all`** (`canon-0-38-schema-shape`, scenarios `atip.schemashape.01-12`; the ATIP author's request in #141; atip/1 Annex S1 items 3 and 4, spec 9.5 and 9.10.2). `canon schema` called the operand of six commands `id`, whatever the id was, gave `canon trace` the value name `ID` and three options the bare value name `ID`, and wrote the four role names into `x-canon.roles` of the thirteen commands every role uses. Command lines and `--input` documents are as they were; what changes is what a tool that reads the schema finds.

- **Operand names.** The operand of `subject new`, `subject show` and `subject move` is `subject`, of `context-pack show` and `context-pack verify` is `pack`, of `trace` is `trace`; no operand of any command is named `id` any more. The name never appears in an input document (it takes the `operands` array, which is read as before; a key named `id` was and still is an unknown key). The value names `SUBJECT_ID` and `PACK_ID` are as they were.
- **Value names.** `canon trace` takes `<TRACE_ID>` (a review id, a commit sha or a finding key, as before), `--skill` takes `SKILL_ID`, `--evaluator` `EVALUATOR_ID` and `--contradicting-trajectory` `TRAJECTORY_ID`. The refusal of a trace operand has `field` `TRACE_ID` where it had `ID`, and its message names `TRACE_ID`; what is accepted and refused, the codes, `received` and the domains are 0.37's. No value name `ID` is left in the tree.
- **Roles.** `x-canon.roles` of a command is the string `"all"` when the steps of all four roles use it, and the array of role names otherwise (the empty array is a command only a human runs, as before). A tool that reads the schema reads `"all"` as the four roles, and a missing `roles` member means nothing: it is not `all` and not humans only. A reader that assumes an array (`roles.includes("reviewer")`, `roles.map`, `roles.length`) breaks on the thirteen commands below: read `roles === "all" || roles.includes(role)`. `canon schema --as <role>`, `canon context`, `canon status` and the command blocks of the role guides list the same commands as before (the `roles` arrays of `canon context` are unchanged).
- **The two forms, said once.** The root of the tree says them in `x-canon.rolesForm` (a filtered tree has it beside `x-canon.as`); no group or command document repeats it. The skill guide and the website schema section (English and Korean) say the same.
- **Bytes.** The tree of `canon schema --json` was 25,709 bytes in 0.37.0. The same tree with this change applied is 25,252: 598 bytes fewer for `"all"` in place of four names in 13 commands (13 × 46, 2.3% of the tree), 141 bytes more for the declaration at the root (`,"x-canon":{"rolesForm":"…"}`), 457 fewer in all (1.8%).

| name | 0.37 | 0.38 |
|---|---|---|
| `subject new` operand | named `id`, value name `SUBJECT_ID` | named `subject`, value name `SUBJECT_ID` |
| `subject show` operand | named `id`, value name `SUBJECT_ID` | named `subject`, value name `SUBJECT_ID` |
| `subject move` operand | named `id`, value name `SUBJECT_ID` | named `subject`, value name `SUBJECT_ID` |
| `context-pack show` operand | named `id`, value name `PACK_ID` | named `pack`, value name `PACK_ID` |
| `context-pack verify` operand | named `id`, value name `PACK_ID` | named `pack`, value name `PACK_ID` |
| `trace` operand | named `id`, value name `ID` (`<ID>` in the help, `field` `ID` in a refusal) | named `trace`, value name `TRACE_ID` (`<TRACE_ID>` in the help, `field` `TRACE_ID` in a refusal) |
| `dispatch begin --skill` | value name `ID` | value name `SKILL_ID` |
| `evidence audit --evaluator` | value name `ID` | value name `EVALUATOR_ID` |
| `strategy rollback --contradicting-trajectory` | value name `ID` | value name `TRAJECTORY_ID` |
| `completion` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `context` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `divergence list` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `finding list` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `format` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `gate check` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `query` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `retrieve` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `schema` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `search` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `skills show` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `status` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |
| `trace` roles | `x-canon.roles` is `["planner","implementer","reviewer","orchestrator"]` | `x-canon.roles` is `"all"` |

**A second of 60 is refused in every time option** (`canon-0-38-date-refusals`, scenarios `atip.daterefusals.01-05`; review findings `canon-0-37-option-forms_1_1` and `_1_2`; RFC 3339 5.7): `--approval-at` (`evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback`), `--expiry` (`divergence add`, `divergence defer`, `divergence accept`), `--as-of` (`divergence list`), `--before` (`export`, `purge`), `--after` (`export`) and `--since` (`query`) took `2030-01-01T23:59:60Z` in 0.37.0 as the second after `23:59:59`. canon's time is UTC without a table of leap seconds, so that instant would have two spellings (this one and the second after the preceding second, which `23:59:59Z` plus one second writes as the next day's `00:00:00Z`) and two signature bytes. Now every value whose second is 60 is refused with `USAGE` (exit 2, `field` the option, `received` the value, nothing written), whatever the minute, the hour, a fraction or an offset; the message says a leap second is not accepted and gives the spelling of the same instant.

| value | 0.37 | 0.38 | move |
|---|---|---|---|
| `2030-01-01T23:59:60Z`, `2030-01-01T10:00:60Z`, `2030-01-01T23:59:60.5Z`, `2030-01-01T23:59:60+01:00` | taken, as the instant one second after the second 59 | refused with `USAGE`; the message names the same instant, the second after the preceding second (`2030-01-02T00:00:00Z`, `2030-01-01T10:01:00Z`, `2030-01-02T00:00:00.500Z` and `2030-01-01T23:00:00Z` for the four values), and names none when that second is past 9999-12-31 | write the second after the preceding second, as the message names it (the next day's `00:00:00Z` after a `23:59:59Z` second, the next minute after `10:00:59Z`; with the fraction and the offset converted when there are any); a signature over a leap-second `--approval-at` is made again over the new spelling |

### Added

- **`canon artifacts prune` deletes the blobs no record binds any more** (`canon-0-38-artifacts-prune`, scenarios `artifacts.prune.01-15`; issue #138). The artifact store only grew: a report written anew on every run adds a blob per run, and nothing took them out (this repo held 174 blobs, 59.7 MiB, and the gate and `artifacts verify` read 9 of them, 3.7 MiB). The command is the orchestrator's, one of the six destructive leaves, so the bare run is the preview and `--commit --plan-digest <digest>` deletes.
  - **What stays.** A blob stays for every reason that holds, and the preview names each kept blob's reasons: `latest-evidence` (the latest evidence of a task or of a `(project, scenario)` binds it, the set `artifacts verify` and `gate check` read), `current-review` (a review still in effect binds it), `staged` (a record not promoted yet binds it) and, with `--keep-days N` (a whole number from 1), `within-keep-days` (an evidence record or a review written in the last `N` days, in the ledger or its archive, binds it). Every other blob of the configured store is deleted, so `artifacts verify` and `gate check` answer as they did.
  - **The preview** counts the blobs and bytes that go and stay (`data.delete`, `data.keep`, `data.keep.reasons`, `data.keep.items`), lists the blobs to delete a page at a time in `data.blobs` (`--limit`, `--cursor`, `--all`; `meta.page` pages it and the totals are the whole's), exits 0 with `committed: false`, and leads `meta.next` with the exact `--commit` command (the next page follows it). With nothing to delete it says so and offers no `--commit`.
  - **The plan digest** covers the blobs to delete, the blobs to keep with their reasons and a digest of every record the plan read, so evidence bound since the preview, or a record that changed, is `PLAN_STALE` (exit 2) and nothing is deleted; `--commit` without `--plan-digest` is refused as for the other destructive leaves. A repo whose ledger, staging area or archive cannot be read in full is refused (exit 2): the keep list is then not known, and a blob is never deleted on a guess. A commit holds the repository write lock and the artifact-store lock while it deletes.
  - **An object-store tier** (`artifact_store: { backend: <tier> }`) is pruned by the same rule: the objects of the tier go, and so does a copy left in the local directory of such a repo. The preview says that deleting an object cannot be undone (the tier keeps no other copy) and counts the objects. A tier that cannot be listed is refused (`ARTIFACTS_STORE_UNAVAILABLE`, exit 2); a delete it refuses before anything was deleted is `ARTIFACTS_STORE_FAILED` (exit 1), and the kept objects are never touched.
  - **A delete that stops part-way** is the new code `ARTIFACTS_PRUNE_INCOMPLETE` (exit 1, not retryable; reasons `ARTIFACTS_STORE_FAILED` and `WRITE_FAILED`): `data.deleted` says what was deleted and `meta.next` leads with `canon artifacts verify`; a new preview lists what remains.
  - **Git.** A deleted local blob leaves the working tree, so commit the removal with the ledger; it stays in git history, and shrinking that history is the repo owner's call, not this command's. The skill guides (`canon`, `canon-gate`, `canon-storage`, the implementer's and the orchestrator's) say so, and the implementer is told not to run it.
  - `ObjectBlobStore` gains `list_sized` (digests with their sizes) and `delete`; `Plan::unpaged` leaves `--limit`, `--cursor` and `--all` out of the preview and commit calls a plan writes (the digest never covered them); the destructive leaves of the CLI are now six (`purge`, `artifacts move`, `artifacts prune`, `migrate`, `ledger compact`, `tier age`).

- **`code_scopes` in the policy gives a scenario area or surface the code paths its evidence is about** (`canon-0-38-code-scopes`, scenarios `gate.code-scopes.01-17`, #130). A key is the area of a scenario id (`core`) or its surface (`app.bulkread`, `area.surface`), its value a list of path patterns of the `code.exclude` glob kind; a scenario's scope is its surface's key, else its area's key, else none. The policy is the human's to approve: a policy edited after its approval still fails closed (`POLICY_APPROVAL_STALE`) and declares no scope, and a policy nobody approved declares none either. `canon brief approve` (and the dashboard's approval) records the policy approval in its own call, but not when the policy's `code_scopes` differs from the last approved policy's (the approved bytes are found in git history by their digest; when they cannot be found, every key now declared counts as changed): it approves the brief, leaves the policy approval stale so the gate fails closed (`POLICY_APPROVAL_STALE`) until a human runs `canon policy approve`, and says so, naming the changed keys (`--json`: `policyApproved` false and `policyHeld`, the keys). A first policy approval with no earlier one, a policy whose `code_scopes` is unchanged, and a policy without the key behave as before. `canon status` and `canon gate check` warn, and never refuse, about a pattern that matches no file of the code tree, a key that matches no scenario and a key that is not a map of non-empty lists of patterns (warning `CODE_SCOPES_UNMATCHED`; gate check's advisory `code_scopes`), and only in a repo that declares scopes. `canon status --json` gives a chore's entry in `briefs[]` a `scopeExempt` (`{scenarios, keys}`) and `canon gate check` an advisory `chore_code_scopes`. The starter policy writes no scope.

### Changed

- **The refusal of a date, a time or an offset that does not exist says what does not exist** (`canon-0-38-date-refusals`). `2026-02-30`, `2026-02-29` in a common year, `2026-04-31`, month `13`, hour `25`, minute `61`, second `61` and an offset of `+24:00` (or `+01:60`) are refused as before (`USAGE`, exit 2, `received` the value) in the twelve places, and the message names the part: `day 30 does not exist in 2026-02 (it has 28 days)`. It said only that the value was not the RFC 3339 spelling, which is what a misspelled value is told, and the two were not told apart. A value spelled wrong (`2026-2-30`) is refused with the 0.37 sentence, unchanged. What is taken is unchanged except the second of 60 (Breaking).
- `finding close` records the role the call declared (`canon-0-38-finding-closer`): the closing version's `actor.role` is the declared role, else `--role`, else absent. It was `reviewer` whatever the caller was (`--role` defaulted to it), so a close by an implementer or a release agent read as a reviewer's. The actor stays `canon` unless `--actor` says otherwise. The version that raised the finding is untouched, and so is every close written by 0.37 or before: they are read as written (`reviewer`).
- `canon finding list` names, for each closed finding, who closed it and under which role: `closedBy` and `closedRole` in `--json` (both absent for an open finding, `closedRole` absent for a close that declared none; `--fields` takes them) and a `closed by` column in the table (`actor (role)`, `-` while open).
- The guides say who closes: the `role-reviewer` guide lists `finding close` and the `role-implementer` guide has none (an implementer reports a fix and the reviewer closes it; the implementer closing `fixed` still works).
- **An approved chore asks for no new evidence from a scenario when no path in its code scope changed since its latest evidence** (`canon-0-38-code-scopes`, #130). Before, an approved chore over code that changed since a scenario's latest evidence asked for that scenario's evidence again, the whole suite when the code was one app file. Now a scenario with a scope is let go when the paths that differ between the code tree of its latest evidence and the code tree now (added, modified, deleted, and a renamed file by its old and its new path; whatever another change edited after the approval too) match none of the patterns of its scope. A path that matches asks for the scenario, and the refusal names the first three such paths and how many there are, per scenario, with the one batch command as before; the ship guard, `canon status` and `canon gate check` read one rule, and the chore's line says how many scenarios the scopes let go and by which keys. A key none of whose patterns matches a file of the current code tree declares no scope (the misspelt `Core/**` for `core/` never exempts: matching is byte-exact, also on a case-insensitive disk), and so does a key whose list is empty, which is malformed: both are warned, and their scenarios follow the 0.37 rule. A scenario with no scope, a policy without the key, a record with no code tree, an old tree that cannot be had (the commit is gone, or the evidence was recorded over uncommitted code) and a repo without git keep the 0.37 rule: the exemption stands only when the difference was computed. The change-level review, the declared-surface and commits-behind rules of freshness and the re-verification after a blocker finding are as they were. A shared file (a lock file, a build setting, a fixture) has to be written in the scope that depends on it: a scope narrower than the real dependency reads old evidence as current, which the human's approval of the policy and the review of the chore are there to catch.

### Fixed

- **Two tests no longer depend on chance or on who runs them** (`canon-0-38-test-determinism`; tests only, canon's behaviour, output and records are unchanged). `every_spec_example_document_writes_what_its_flags_write` masked a record's 8-character digest only when it held a digit, so an all-letter digest (`cfcaaadc`) made two runs' file names differ, about one run in 25 to 30; the mask now takes lower-case hex words of 8, 12 and 40 or more characters with or without a digit, and a table test shows `cfcaaadc` and `abcdefab` masked in a name and a body while two runs that write different content still differ. `authoring_init_93` and the other test files that start canon inherited the caller's `CANON_ROLE` and `CANON_ACTOR`; every test now starts the binary from `tests/support/hermetic.rs`, which carries neither, and `tests/hermetic_env.rs` fails a test file that does not.

## 0.37.0 (2026-11-06)

canon declares atip/1 1.5 and meets its L2 with `\p{White_Space}` patterns, gives an option of one name one rule of values in every command (ids, one-line names and sentences trimmed, rounds and limits from 1, RFC 3339-only time options, exact `--providers`, `finding close` refusing `open`), asks no new evidence of an approval whose code tree is unchanged, and takes the `atip` crate and the checker at atip v0.2.0. It is BREAKING for callers: the Breaking tables below name every value and code that moved.

### Breaking

**An option of the same name takes the same value in every command that has it** (`canon-0-37-option-values`, scenarios `atip.optionvalues.01-16`; atip/1 spec 9.7 and Annex V2, `approaches/checker.md` L1.one-meaning-values). In 0.36.0 the same name had several rules: a command refused for a reason another accepted, and a command with no check recorded a value with a line break in it. Every option of a name now has one domain, and `canon schema` declares that one (`tests/atip_optionvalues.rs` reads every command document and fails when two commands declare two). There are three value rules:

- an **id** (`--project`, `--role`, `--domain`) is a kebab slug: lowercase letters and digits, one hyphen between them. `--project a-` and `--project a--b` were taken by 0.36.0; `--domain` was held to the slug by `subject new` alone, and `query` and `retrieve` take it now. The spec root ids of `canon.yaml` are not changed: the model reads the ids it read, and only the option is stricter (the spec root ids of this repository are `canon` and `platformer`, and the other eleven repositories measured have `root`: every one is a kebab slug). `divergence accept --role` is judged by the id rule, then by the permission: only the reviewer step accepts a divergence.
- a **name** (`--actor`, `--approver`, `--relayed-via`) and a **sentence** (`--reason`, `--summary`, `--override-reason`) are one line of text: the white space around the value is taken and trimmed, and the value is refused when it is empty once trimmed, or when a control character (a tab, an escape), a line break or U+0085, U+2028, U+2029 is inside it. A space inside stays as it is. `canon schema` writes the class `[^\p{Cc}\p{Zl}\p{Zp}]` in the one pattern of the six options.
- the bounds: `--round` starts at 1 in every command (`divergence add`, `defer` and `resolve` took 0), `--limit` starts at 1 in every command (`retrieve` took 0; `search --limit` took 1 to 4,294,967,295 and takes 1 to the largest safe integer like the other listings), and `finding close` takes `fixed`, `rejected` or `deferred` and refuses `--disposition open` (0.36.0 reopened a finding with it; a defect that came back is a new `finding add` now, and `finding add --disposition open` is as it was). `dispatch begin --regime` declares the key `retrieve --regime` declares, which it refused already (`canon schema` had no domain for it).

The code of a refusal is the one the command used for that option; a command that had no check says its own subject's argument code. The tool of a relayed approval (`--relayed-via`) and the relayed `--actor` are still one word, a check beside the domain that is the same on `brief approve`, `policy approve`, `divergence accept` and `migrate`.

| option | commands | 0.36.0 took (class) | 0.37 | move |
|---|---|---|---|---|
| `--actor` | `dispatch begin`, `divergence accept`, `divergence add`, `divergence defer`, `divergence resolve`, `feature new`, `finding close`, `review change`, `review scenario`, `scenario new`, `subject move`, `subject new` | `blank`, `empty`, `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `DISPATCH_ARGUMENT_INVALID` (`dispatch begin`); `DIVERGENCE_ARGUMENT_INVALID` (`divergence accept`, `divergence add`, `divergence defer`, `divergence resolve`); `FINDING_ARGUMENT_INVALID` (`finding close`); `REVIEW_ARGUMENT_INVALID` (`review change`, `review scenario`); `SCAFFOLD_ARGUMENT_INVALID` (`feature new`, `scenario new`); `SUBJECT_ARGUMENT_INVALID` (`subject move`, `subject new`) | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--actor` | `evidence add`, `evidence audit` | `blank`, `empty`, `escape-inside`, `other-control`, `tab-inside` | refused with `EVIDENCE_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--actor` | `finding add` | `escape-inside`, `other-control`, `tab-inside` | refused with `FINDING_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--actor` | `brief approve`, `migrate`, `policy approve` | `escape-inside`, `other-control` | refused with `USAGE` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--approver` | `strategy approval-payload` | `blank`, `empty`, `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `STRATEGY_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--approver` | `divergence accept`, `migrate`, `policy approve` | `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `APPROVAL_INVALID` (`policy approve`); `DIVERGENCE_ARGUMENT_INVALID` (`divergence accept`); `USAGE` (`migrate`) | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--approver` | `brief approve` | `escape-inside`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `APPROVAL_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--approver` | `evidence add`, `evidence approval-payload` | `escape-inside`, `other-control`, `tab-inside` | refused with `EVIDENCE_APPROVAL_INVALID` (`evidence add`); `EVIDENCE_ARGUMENT_INVALID` (`evidence approval-payload`) | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--relayed-via` | `brief approve`, `divergence accept`, `migrate`, `policy approve` | `escape-inside`, `other-control` | refused with `USAGE` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--reason` | `divergence add`, `divergence defer` | `blank`, `empty`, `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `DIVERGENCE_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--reason` | `divergence accept`, `strategy rollback` | `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `DIVERGENCE_ARGUMENT_INVALID` (`divergence accept`); `STRATEGY_ARGUMENT_INVALID` (`strategy rollback`) | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--reason` | `subject move` | `escape-inside`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `SUBJECT_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--reason` | `finding close` | `escape-inside`, `other-control`, `tab-inside` | refused with `FINDING_REASON_REQUIRED` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--summary` | `subject new` | `blank`, `empty`, `escape-inside`, `lf-cr`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `SUBJECT_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--summary` | `evidence add`, `evidence audit` | `blank`, `empty`, `escape-inside`, `other-control`, `tab-inside` | refused with `EVIDENCE_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character; give the value, or leave the option out (the option's own default stays) |
| `--summary` | `finding add` | `escape-inside`, `other-control`, `tab-inside` | refused with `FINDING_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--override-reason` | `subject move` | `escape-inside`, `nel-ls-ps-inside`, `other-control`, `tab-inside`, `vt-ff-inside` | refused with `SUBJECT_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--override-reason` | `evidence add`, `evidence audit` | `escape-inside`, `other-control`, `tab-inside` | refused with `EVIDENCE_ARGUMENT_INVALID` | write it as one line of plain text: a space for a tab, no line break and no control character |
| `--project` | `divergence accept`, `divergence add`, `divergence defer`, `divergence resolve`, `evidence add`, `evidence approval-payload`, `evidence audit`, `feature new`, `review change`, `review scenario`, `scenario new` | `hyphen-end`, `hyphen-twice` | refused with `USAGE` | name the spec root by a kebab slug; `canon.yaml` keeps the root ids it has (no repo measured has one that is not a slug) and a repo with one spec root needs no `--project` |
| `--domain` | `query` | `empty`, `hyphen-end`, `hyphen-start`, `hyphen-twice`, `space-around`, `space-inside`, `underscore`, `uppercase` | refused with `QUERY_ARGUMENT_INVALID` | give the slug the subject was created with (`subject new --domain` has always held it to a kebab slug) |
| `--domain` | `retrieve` | `hyphen-end`, `hyphen-start`, `hyphen-twice`, `space-around`, `space-inside`, `underscore`, `uppercase` | refused with `USAGE` | give the slug the subject was created with (`subject new --domain` has always held it to a kebab slug) |
| `--round` | `divergence add`, `divergence defer`, `divergence resolve` | `zero` | refused with `DIVERGENCE_ARGUMENT_INVALID` | the first round is 1, as in `finding add` |
| `--limit` | `retrieve` | `zero` | refused with `USAGE` | ask for 1 or more |
| `--disposition` | `finding close` | `open` | refused with `USAGE` | record the defect that came back as a new finding (`finding add`, the next `--seq`) |

The classes of the third column:

- `empty`: an empty value
- `blank`: only white space (spaces, a tab)
- `lf-cr`: a line feed or a carriage return inside the value
- `tab-inside`: a tab inside the value
- `escape-inside`: an escape character inside the value
- `vt-ff-inside`: a vertical tab or a form feed inside the value
- `nel-ls-ps-inside`: U+0085, U+2028 or U+2029 inside the value
- `other-control`: a control character that has no class of its own inside the value: U+0001-0008, U+000E-001A, U+001C-001F, U+007F, U+0080-009F except U+0085 (U+0000 cannot be given on a command line)
- `uppercase`: an uppercase letter
- `underscore`: an underscore
- `hyphen-end`: a hyphen at the end (`a-`)
- `hyphen-start`: a hyphen at the start
- `hyphen-twice`: two hyphens in a row
- `space-inside`: a space inside
- `space-around`: a space around
- `zero`: 0
- `open`: the value `open`

**Values recorded without the white space around them.** `--actor`, `--approver`, `--relayed-via`, `--reason`, `--summary` and `--override-reason` record, and sign, the trimmed value in every command that takes them: ` alice ` is `alice` in the record, in the `Approved:` line and in the bytes `evidence approval-payload` and `evidence add` sign. 0.36.0 recorded them as given, except `finding close --reason`, the relayed `--actor` and `brief approve --approver`, which it trimmed.

**A signer hashes the trimmed reason.** `strategy rollback` records the trimmed reason and builds the signed text (`strategy:<id>:rollback:<sha256(reason)>`) from it. A signature made over the sha256 of a padded reason is `STRATEGY_SIGNATURE_INVALID` in 0.37 (it verified in 0.36.0); a signature over the trimmed reason verifies whichever way the reason is spelled on the command line. The trim is the command-line parser's: the library function `canon_learn::rollback_strategy_authenticated` hashes the reason it is given, so a caller of the library trims first.

**Values 0.37 takes that 0.36.0 refused.** The white space around a value was refused, and is taken and trimmed now, for the approver of `evidence add` and `evidence approval-payload`, for `--actor`, `--summary` and `--override-reason` of `evidence add`, for `--actor` and `--summary` of `finding add`, for `--reason` and `--override-reason` of `subject move`, and for `--relayed-via` (` ask ` was `USAGE`). The same holds for `--actor`, `--summary` and `--override-reason` of `evidence audit` when a line break wraps the value (a newline, a vertical tab, a form feed, a carriage return, U+0085, U+2028 or U+2029 around `x`; 0.36.0 took a space, a tab or a no-break space around it and refused the rest with `EVIDENCE_ARGUMENT_INVALID`), and for `--reason` of `finding close` when a newline, a carriage return, U+0085, U+2028 or U+2029 wraps it (0.36.0: `FINDING_REASON_REQUIRED`; a space or a tab around it was taken). This loosens a rule; no caller breaks.

**Codes that moved with the rules.** A blank `--approver` of a relayed `brief approve`, `policy approve` or `divergence accept` is `APPROVAL_INVALID` for the first two, as the human's own was (0.36.0: `USAGE`), and `DIVERGENCE_ARGUMENT_INVALID` for `divergence accept` (0.36.0: `USAGE`); a `divergence accept --role` that is no kebab slug is `USAGE` (0.36.0: `DIVERGENCE_DENIED`, reason `NOT_REVIEWER`) and a kebab role that is not `reviewer` is `DIVERGENCE_DENIED` as before; `finding close --disposition open` is `USAGE`, listing the three values it takes; `dispatch begin` with a malformed `--regime` is `USAGE` as before, answered from the declared domain. Four more, each refused before and refused now with another code: `evidence add --approver` with a vertical tab, a form feed, U+0085, U+2028 or U+2029 inside is `EVIDENCE_APPROVAL_INVALID` (0.36.0: `EVIDENCE_ARGUMENT_INVALID`); `retrieve --domain` with an empty value is `USAGE` (0.36.0: `RETRIEVE_INVALID`); `strategy rollback --actor` with a control character inside is `STRATEGY_ARGUMENT_INVALID` (0.36.0: `STRATEGY_SIGNER_DENIED`); and a relayed `divergence accept --actor` with a tab inside is `DIVERGENCE_ARGUMENT_INVALID` (0.36.0: `USAGE`; `brief approve`, `policy approve` and `migrate` keep `USAGE`).

**The time options take RFC 3339 and nothing else, and `--providers` takes the exact names** (`canon-0-37-option-forms`, scenarios `atip.optionforms.01-16`; RFC 3339 5.6, atip/1 Annex V2). In 0.36.0 one time was written in several spellings (a space before it, a one-digit month, a sign on the year, a space for the `T`, the minus sign of Unicode in an offset, a date alone where a signature needs an instant), and a provider list took any case, empty items and spaces. `canon schema` declares one domain for each option now, as a pattern of digits and separators for a time and of names and commas for a list, and `tests/atip_optionforms.rs` runs the table of values inside and outside each domain through the real parser.

- `--approval-at` (`evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback`) takes an RFC 3339 **date-time**: `YYYY-MM-DDTHH:MM:SS`, an optional fraction of a second, then `Z` or `+HH:MM` or `-HH:MM`; four digits for the year and two for the month, the day and each field of the time. `T` and `Z` are read in either case. Canon never stamps the time: the two `approval-payload` leaves read no clock and print the same bytes for the same arguments, the bytes hold the instant as UTC to the nanosecond (one instant written `2030-01-01T10:00:00Z`, `2030-01-01t10:00:00z` or `2030-01-01T19:00:00+09:00` is one payload), and the caller fixes the time once and gives the same value to the signature and to the record. A time that is another instant than the one signed is refused by the signature check (`EVIDENCE_APPROVAL_INVALID` with the reason `SIGNATURE_MISMATCH`, `STRATEGY_SIGNATURE_INVALID`), and nothing is recorded.
- `--expiry`, `--as-of`, `--before`, `--after` and `--since` take an RFC 3339 **full-date** (`2030-01-01`, that day's UTC midnight) or the same date-time. Lowercase `t` and `z` are still read. A date or a time that does not exist (`2026-02-30`, 25:00) is refused as before, and so is an `--after` later than `--before`.
- `--providers` (`init`, `skills install`, `skills check`, `skills doctor`) takes `none`, or one or more of `claude`, `codex`, `omp`, `pi`, in lowercase, joined by single commas. `init` declares the domain now (0.36.0 had it checked by the handler alone), so the four commands refuse the same values. A name written twice is still taken, and `skills.providers` in `canon.yaml` is a setting, not an option, and is read as before.

A refused value is `USAGE` for a time, as the other spellings it did not read were, and for a list `INIT_ARGUMENT_INVALID` (`init`) or `SKILLS_ARGUMENT_INVALID` (the three `skills` commands), the codes an unknown name had. The refusal comes before anything is read, so nothing is written, and it names `--providers` as its `field` and the value as its `received`. The words moved with the domain: `init --providers gemini` says `--providers is not a list of providers: none, or one or more of claude, codex, omp, pi (lowercase, joined by single commas)`, not the handler's ``invalid provider `gemini` ``; the conformance expectations `init-providers-refused-unknown` (step 1), `atip-1-1-schema-documents` (step 1) and `usage-removed-spellings` (step 16, the document of `query`) changed with it. An empty `--providers` was an explicit empty choice in 0.36.0 and is refused now: `--providers none` is the one. The values 0.36.0 refused already (a time without seconds or without an offset, a list with `none` beside a name or with an unknown name, a year of five digits) stay refused and have no row.

| option | commands | 0.36.0 took (class) | 0.37 | move |
|---|---|---|---|---|
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `date-only` | refused with `USAGE` | write the date-time the date stood for: `2030-01-01T00:00:00Z` (0.36.0 read a date as that day's UTC midnight, so the payload bytes and a signature made over them are the same); to approve at another moment make the signature again over the payload of the new date-time and give `evidence add` or `strategy rollback` that value |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `leading-space` | refused with `USAGE` | write the value without the white space before it, and with the time (`2030-01-01T00:00:00Z` for the midnight the date was read as); the signature is made again only for another moment |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `space-inside` | refused with `USAGE` | write the date without the white space inside it and with the time (`2030-01-01T00:00:00Z`) |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `one-digit-month` | refused with `USAGE` | write the month with two digits and add the time (`2030-01-01T00:00:00Z`) |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `one-digit-day` | refused with `USAGE` | write the day with two digits and add the time (`2030-01-01T00:00:00Z`) |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `signed-year` | refused with `USAGE` | write the year with four digits and no sign (`+2030-01-01` was the year 2030) and add the time (`2030-01-01T00:00:00Z`) |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `year-not-4-digits` | refused with `USAGE` | write the year with four digits (`0230-01-01T00:00:00Z` for `230-01-01`) |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `space-separator` | refused with `USAGE` | write `T` for the space (`2030-01-01T10:00:00Z`); the instant is the same, so the payload bytes and the signature are unchanged |
| `--approval-at` | `evidence add`, `evidence approval-payload`, `strategy approval-payload`, `strategy rollback` | `unicode-minus` | refused with `USAGE` | write the offset with the hyphen-minus of ASCII (`-02:00`); the instant is the same, so the payload bytes and the signature are unchanged |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `leading-space` | refused with `USAGE` | write the date or the time without the white space before it |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `space-inside` | refused with `USAGE` | write the date without the white space inside it (`2030-01-01`) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `one-digit-month` | refused with `USAGE` | write the month with two digits (`2030-01-01`) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `one-digit-day` | refused with `USAGE` | write the day with two digits (`2030-01-01`) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `signed-year` | refused with `USAGE` | write the year with four digits and no sign (`+2030-01-01` was the year 2030) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `year-not-4-digits` | refused with `USAGE` | write the year with four digits (`0230-01-01` for `230-01-01`) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `space-separator` | refused with `USAGE` | write `T` for the space between the date and the time (`2030-01-01T10:00:00Z`) |
| `--expiry`, `--as-of`, `--before`, `--after`, `--since` | `divergence accept`, `divergence add`, `divergence defer`, `divergence list`, `export`, `purge`, `query` | `unicode-minus` | refused with `USAGE` | write the offset with the hyphen-minus of ASCII (`-02:00`) |
| `--providers` | `init`, `skills check`, `skills doctor`, `skills install` | `empty` | refused with `INIT_ARGUMENT_INVALID` (`init`); `SKILLS_ARGUMENT_INVALID` (`skills check`, `skills doctor`, `skills install`) | write `none` for no provider, or leave the option out (the command then follows `canon.yaml`, the install lock or the harnesses it detects) |
| `--providers` | `init`, `skills check`, `skills doctor`, `skills install` | `blank` | refused with `INIT_ARGUMENT_INVALID` (`init`); `SKILLS_ARGUMENT_INVALID` (`skills check`, `skills doctor`, `skills install`) | write `none` for no provider, or leave the option out |
| `--providers` | `init`, `skills check`, `skills doctor`, `skills install` | `uppercase` | refused with `INIT_ARGUMENT_INVALID` (`init`); `SKILLS_ARGUMENT_INVALID` (`skills check`, `skills doctor`, `skills install`) | write the names in lowercase: `claude`, `codex`, `omp`, `pi`, `none` |
| `--providers` | `init`, `skills check`, `skills doctor`, `skills install` | `empty-item` | refused with `INIT_ARGUMENT_INVALID` (`init`); `SKILLS_ARGUMENT_INVALID` (`skills check`, `skills doctor`, `skills install`) | write one comma between two names and none at the start or the end (`claude,pi`) |
| `--providers` | `init`, `skills check`, `skills doctor`, `skills install` | `space-around` | refused with `INIT_ARGUMENT_INVALID` (`init`); `SKILLS_ARGUMENT_INVALID` (`skills check`, `skills doctor`, `skills install`) | write the list without a space before it, after it or beside a comma (`claude,pi`) |

The classes of the third column:

- `date-only`: a date with no time (`2030-01-01`)
- `leading-space`: white space before the value (a space, a tab, a no-break space)
- `space-inside`: white space between the parts of a date (`2030- 01-01`)
- `one-digit-month`: a month of one digit (`2030-1-01`)
- `one-digit-day`: a day of one digit (`2030-01-1`)
- `signed-year`: a sign on the year (`+2030-01-01`)
- `year-not-4-digits`: a year of fewer than four digits (`230-01-01`)
- `space-separator`: a space for the `T` between the date and the time
- `unicode-minus`: U+2212, the minus sign, for the `-` of an offset
- `empty`: an empty value (0.36.0: no provider)
- `blank`: only white space (0.36.0: no provider)
- `uppercase`: an uppercase letter in a name or in `none` (`Claude`, `NONE`)
- `empty-item`: an empty item (`claude,,pi`, `claude,`, `,omp`)
- `space-around`: white space around the list or beside a comma (` claude`, `claude, pi`)

### Changed

- **A chore approval over an unchanged code tree asks for no evidence** (`canon-0-37-approval-evidence`, scenarios `gate.approval-tree.01-13`, #130). `canon brief approve` and the dashboard's approval record the code tree of the work tree at that moment, the tree an evidence record binds (`.canon/`, the spec roots and the `code.exclude` globs left out, uncommitted code included), in the approval line as `(code tree <id>)`: `Approved: <who> <when> — "<words>" [(relayed by <role> <actor> via <tool>)] (code tree <id>) (brief sha256:<digest>)`. The marker is outside the brief digest, so it changes nothing the approval binds and the relay marker reads back as before; approving again over other code records the new tree, and a repeat over the same code still writes nothing. A repository that is not a git work tree, or has no commit, records no tree and raises no error. A chore whose recorded tree is the current code tree asks for no evidence at all, whatever tree each scenario's latest evidence is on: the chore changed no code since the human approved it. Its change-level review is still asked, and it must be a review of this code (a change review records the code tree it saw): a brief edited after the approval needs a new review, and so does a review of other code. `subject move --to shipped`, `canon status` and `canon gate check` read the one rule; the chore's line in `canon status` says "the code tree is the one it was approved on, so it asks for no evidence" and its `briefs[]` entry carries `treeUnchanged: true`. Over other code the rule of 0.36 stands: evidence recorded after the approval or on the current tree, and one batch command. An approval written before 0.37, or with no commit, records no tree and is judged exactly as before; nothing rewrites it. The gate asks for less in one case: a chore whose code arrives after its approval and which is then approved again over that code, with no evidence recorded for it, asks for no evidence; the earlier change review saw other code, so it no longer counts and the chore is reviewed again over that code (`canon status` and the refusal name it, and `canon status` says the review is still asked only while no review of this code is on record).
- The `(code tree <id>)` marker is outside the brief digest, as the approval time is, so whoever can write `brief.md` can replace it with the current tree and the approval stays approved; it is edited by hand like the approval time, the brief requires it outside the digest, and the diff of `brief.md` is where it shows.
- `canon brief approve --help` spells the approval line with `(code tree <id>)` and says the chore rule; the conformance expectation `usage-removed-spellings` step 14 (that help text) and `status`'s `briefs[]` schema (`treeUnchanged`, shown only when `true`) changed with it.

**canon declares atip/1 1.5 and writes the white space of its domain patterns as `\p{White_Space}`** (`canon-0-37-claim-1-5`, scenarios `atip.claim15.01-15`; atip/1 spec 15.1, 15.4, 15.7, 15.9, Annex V2 and `approaches/migration.md` §10). Every envelope says `meta.contractVersion` `1.5`, a `schema` answer says `meta.schemaVersion` `1.5`, and the tree still claims level `L2`. The rules of 1.4 hold at 1.5 as they were (spec 15.1: the MUSTs of 1.4 bind a 1.5 document): compact JSON, `USAGE` for `--help --json` and `--version --json`, a member at its default left out, a command document that is the call surface only, `commit` and `plan-digest` listed on the five destructive commands. What changes is the spelling of a pattern. Until 0.36 every domain pattern that needed white space listed it by hand, in a class of its own: the space, the tab, the line terminators, U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F, U+205F and U+3000 (25 code points, written out again in each declaration), which a reader could not check against the Unicode property. There was no shorter spelling to reach for: `\s` means something else in ECMAScript (it has U+FEFF and not U+0085) than in Rust (where it is `White_Space`). A 1.5 document may say `\p{White_Space}` and `\P{White_Space}`, outside and inside a class (Annex V2), and Rust `regex` and ECMAScript with the `u` flag read that name the same. The 59 declarations of `canon schema` that listed white space (17 distinct patterns: 7 declarations are the tree's shared options and 52 are in 24 command documents) say it so now. Nothing else about a pattern changed: what each takes and refuses is what it was, which `atip.claim15.04` proves for every one of the 59 places against the pattern 0.36.0 printed (`crates/canon-cli/tests/atip/white_space_0_36.json`) over every scalar value and the near misses of each base, and, for the pattern of `--relayed-via`, over every one of the 1,112,064 scalar values against the standard library's `char::is_whitespace`, which is the property (25 code points). The words of a refusal are the ones they were too, except where a refusal quotes the pattern it was judged by (`--session does not match its pattern …`, in `error.message`): it quotes the pattern as it is declared now. The rules that refuse leading and trailing white space and the rules that accept it are the ones they were; unifying them is `canon-0-37-option-values`.

| | 0.36 (declares 1.4) | 0.37 (declares 1.5) |
|---|---|---|
| the declaration: `meta.contractVersion` of every envelope, `meta.schemaVersion` of a `schema` answer | `1.4` | `1.5` |
| white space in a pattern | listed by hand: 25 code points in each of 59 declarations | `\p{White_Space}` and `\P{White_Space}`, outside and inside a class |
| one line with no leading or trailing white space (`evidence approval-payload --approver`) | `^[^ \t\n\v\f\r…\p{Zl}\p{Zp}…]([^\n\r\v\f…\p{Zl}\p{Zp}]*[^ \t\n\v\f\r…\p{Zl}\p{Zp}…])?$` (the code points are spelled out) | `^\P{White_Space}([\P{White_Space}\p{Zs}\t]*\P{White_Space})?$` (the form of Annex V2) |
| pattern length of `--session`, characters | 93 | 63 |
| pattern length of `--providers`, characters | 435 | 299 |
| pattern length of the 59 declarations together, characters | 6,824 | 4,894 |
| a character that is not a line terminator | `[^\n\r\v\f…\p{Zl}\p{Zp}]` | `[\P{White_Space}\p{Zs}\t]` (`White_Space` is `Zs`, the tab and the seven line terminators) |
| `\s`, `\S` and an alias (`WSpace`, `space`) in a pattern | not I-Regexp | not I-Regexp: a 1.5 document may not use them either |

**Callers:** a 1.4 caller that checks patterns by its own profile can refuse a canon pattern at 1.5, because the escape `\p{White_Space}` is outside the profile of 1.4 (spec 15.9, 15.4): it reads the pattern as a problem or skips that check. A caller that only compiles the pattern, with the Rust `regex` crate or with ECMAScript and the `u` flag, reads it as it did and takes and refuses the same values; the documents keep their shape (nothing was renumbered, no member was added or dropped), so a caller that does not check patterns needs no change. Move a caller that checks patterns by taking `\p{White_Space}` and `\P{White_Space}` into its profile for a document that declares 1.5 (and only then), and read `meta.contractVersion` before it does.

**The proof.** CI runs `atip check --level L2 --contract 1.5 --deep` (the job `atip`, `just atip-deep`; `just atip` runs the interface checks, without `--deep`) with the checker at `atip-check-v0.2.0` and the crate at `atip-crate-v0.2.0`; the fixture's `contractVersion` is `1.5`. `just atip-deep` on the debug build reports `L2 met: 74 MUST passed, 0 MUST failed, 0 MUST unprovided, 7 not applicable, 1 SHOULD advisories` in 3 min 33 s (its report is bound to `atip.claim15.10`), and `L1.patterns` is one of the rows that pass: the checker reads every pattern at the minor canon claims, with the values the fixture lists. The one advisory is the checker's `L1.one-meaning-values` (`--kind` of `gate promote` and `purge`), the one 0.36.0 had. `just atip` reports `L2 interface checks passed (--deep for the rest): 28 MUST passed`.

### Contributors

**The `atip` crate and the checker move to the tags of contract 1.5.0** (`canon-0-37-atip-dep`, https://github.com/journeyWorker/atip, commit c6c1a1d). `canon-cli` takes `atip` at the tag `atip-crate-v0.2.0` (`Cargo.lock` pins c6c1a1d), and CI, `just atip-install`, `just atip` and `just atip-deep` use the checker at `atip-check-v0.2.0`. Canon still declared 1.4 at that change and nothing it printed changed: the output of every command, `canon schema` (the tree, every command document, `--schemas`, `--errors`, `--warnings`, `--error`, `--warning`), the checked-in generated spec and the conformance expectations are byte-for-byte those of 0.36.0. The crate's checks of a pattern and of a document now take the declared minor (`atip::Minor`), which canon passes from `json_out::DECLARED_MINOR`: at 1.4 a domain pattern that uses `\p{White_Space}` or `\P{White_Space}` is a problem (contract 15.7). The 1.5 declaration is a later change (`canon-0-37-claim-1-5`).

## 0.36.0 (2026-11-05)

canon declares atip/1 1.4 and meets its L2, renames its 179 error codes after `<SUBJECT>_<CONDITION>` (the table is below), and takes the `atip` crate and the checker from the atip repository as git dependencies.

### Breaking

**The replacement table of every error code of 0.35** (`canon-0-36-codes-table`, scenarios `atip.codestable.01-12`; atip/1 spec 15.3: a release that renames a code moves every caller in one release, lists the old and the new names in its change record, and keeps no alias). This is the one place that spells the old names. The 0.35 registry held 179 codes and the table has one row for each of them; a code that keeps its name is `kept`, a code that took a new name is `renamed`, a code that said several conditions and now says each with its own code is `split` (the new cell lists every code a caller can meet in its place), several old codes that became one code are `merged`, and a code that no longer exists is `gone`. `exit` and `retryable` read `before → after`; where the new codes differ, the cell lists each value they have (`1 → 1, 2`). `reason` is the `error.reason` the new code carries to tell the old situations apart. `why` says what the change was. The stage sections below keep what each change did and proved; the table is the replacement list of all of them, and `crates/canon-cli/tests/atip_codestable.rs` reads it against the registry, so a row that is missing, a new name that is not registered or an exit that is not the registry's fails a test. Every code of the registry is in the table, as a new name or as a name that stayed: the codes with no 0.35 name (`ARTIFACTS_STORE_DENIED`, `RETENTION_TIERS_CORRUPT`, the `*_UNAVAILABLE` codes and the rest) are listed in the new cell of the old code they came from.

| 0.35 | 0.36 | kind | exit | retryable | `reason` | why |
|---|---|---|---|---|---|---|
| `ADAPTER_EXECUTION_NOT_AUTHORIZED` | `ADAPTER_AUTHORIZATION_FAILED` | renamed | 1 → 1 | no → no |  | a check command's negative answer stays exit 1; named by the condition |
| `ADAPTER_REFUSED` | `ADAPTER_FILE_NOT_FOUND`, `ADAPTER_FILE_DENIED`, `ADAPTER_FILE_INVALID`, `CONFIG_INVALID`, `ADAPTER_FILE_UNAVAILABLE` | split | 2 → 2 | no → no, yes | `POLICY` | one code said several refusals (it was exit 1 at some call sites); each condition has its own code |
| `ADAPTER_RESPONSE_INVALID` | `ADAPTER_VALIDATION_FAILED` | renamed | 1 → 1 | no → no |  | a check command's negative answer stays exit 1; named by the condition |
| `APPROVAL_INCOMPLETE` | `APPROVAL_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `ARTIFACTS_MOVE_REFUSED` | `ARTIFACTS_TIER_INVALID`, `ARTIFACTS_BLOB_CORRUPT`, `ARTIFACTS_BLOB_DENIED`, `ARTIFACTS_STORE_INVALID`, `ARTIFACTS_STORE_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `ARTIFACTS_STORE_FAILED` | `ARTIFACTS_STORE_INCOMPLETE`, `ARTIFACTS_STORE_FAILED` | split | 1 → 1 | yes → yes |  | a write that stopped after blobs were stored is `ARTIFACTS_STORE_INCOMPLETE`; `ARTIFACTS_STORE_FAILED` stays for a write that kept nothing |
| `ARTIFACTS_STORE_UNREACHABLE` | `ARTIFACTS_STORE_UNAVAILABLE`, `ARTIFACTS_STORE_REQUIRED`, `ARTIFACTS_STORE_INVALID`, `ARTIFACTS_STORE_DENIED`, `ARTIFACTS_DIGEST_INVALID`, `CONFIG_INVALID` | split | 2 → 2 | yes → no, yes | `ARTIFACT_STORE` | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `ARTIFACTS_VERIFY_FAILED` | `ARTIFACTS_VERIFY_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `BATCH_INCOMPLETE` | `BATCH_INCOMPLETE` | kept | 1 → 1 | no → no |  | unchanged |
| `BRIEF_APPROVE_REFUSED` | `BRIEF_NOT_FOUND`, `BRIEF_INVALID` | split | 2 → 2 | no → no | `BLOCKERS`, `UNAPPROVABLE` | a batch refusal is the first refused id's own code with every refusal in `error.details` |
| `BRIEF_CHANGED_SINCE_APPROVAL` | `BRIEF_APPROVAL_STALE` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `BRIEF_CHANGED_SINCE_PAGE_LOAD` | `BRIEF_PAGE_STALE` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `BRIEF_HAS_BLOCKERS` | `BRIEF_CHECK_FAILED` | renamed | 1 → 1 | no → no | `BLOCKERS` | the name follows `<SUBJECT>_<CONDITION>` |
| `BRIEF_NOT_FOUND` | `BRIEF_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `BRIEF_UNAPPROVABLE` | `BRIEF_INVALID` | renamed | 2 → 2 | no → no | `UNAPPROVABLE` | the name follows `<SUBJECT>_<CONDITION>` |
| `BRIEF_UNAPPROVED` | `BRIEF_APPROVAL_REQUIRED` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `BRIEF_UNREADABLE` | `BRIEF_DENIED`, `BRIEF_INVALID`, `BRIEF_NOT_FOUND`, `BRIEF_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `BRIEF_WRITE_FAILED` | `BRIEF_WRITE_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `CHANGE_ADOPTION_INCOMPLETE` | `CHANGE_ADOPTION_INCOMPLETE` | kept | 1 → 1 | no → no |  | unchanged |
| `CHANGE_AMBIGUOUS` | `CHANGE_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `CHANGE_EXISTS` | `CHANGE_EXISTS` | kept | 2 → 2 | no → no |  | unchanged |
| `CHANGE_INVALID_ARGUMENT` | `CHANGE_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `COMMAND_REQUIRED` | `COMMAND_REQUIRED` | kept | 2 → 2 | no → no |  | unchanged |
| `CONFIG_CHECK_FAILED` | `CONFIG_CHECK_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `CONFIG_MISSING` | `CONFIG_REQUIRED` | renamed | 2 → 2 | no → no |  | the error is `CONFIG_REQUIRED`; the warning of `canon status` keeps the name `CONFIG_MISSING` |
| `CONFIG_UNREADABLE` | `CONFIG_INVALID`, `CONFIG_DENIED`, `CONFIG_REQUIRED`, `CONFIG_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the error says its cause; the warning of the same situation keeps the name |
| `CONTEXT_GIT_UNAVAILABLE` | `CONTEXT_GIT_REQUIRED` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `CONTEXT_INPUT_MISSING` | `CONTEXT_INPUT_NOT_FOUND` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `CONTEXT_MANIFEST_INVALID` | `CONTEXT_MANIFEST_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `CONTEXT_OBJECT_CONFLICT` | `CONTEXT_OBJECT_CONFLICT` | kept | 1 → 2 | no → no |  | the name stays; a refusal is exit 2 |
| `CONTEXT_PACK_NOT_FOUND` | `CONTEXT_PACK_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `CONTEXT_PACK_TAMPERED` | `CONTEXT_PACK_VERIFY_FAILED`, `CONTEXT_PACK_CORRUPT` | split | 1 → 1, 2 | no → no |  | `context-pack verify` answers exit 1; every other reader of the pack refuses with exit 2 |
| `CONTEXT_SECRET_DETECTED` | `CONTEXT_INPUT_INVALID` | renamed | 2 → 2 | no → no | `SECRET` | the name follows `<SUBJECT>_<CONDITION>` |
| `CONTEXT_UNSAFE_PATH` | `CONTEXT_PATH_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `CURSOR_INVALID` | `CURSOR_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `DASHBOARD_BAD_REQUEST` | `DASHBOARD_REQUEST_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DASHBOARD_CONFIG_INVALID` | `CONFIG_INVALID` | renamed | 2 → 2 | no → no | `DASHBOARD` | the name follows `<SUBJECT>_<CONDITION>` |
| `DASHBOARD_FAILED` | `DASHBOARD_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `DASHBOARD_NOT_BUILT` | `DASHBOARD_UNSUPPORTED` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `DASHBOARD_ORIGIN_REFUSED` | `DASHBOARD_REQUEST_DENIED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DASHBOARD_PORT_IN_USE` | `DASHBOARD_PORT_UNAVAILABLE` | renamed | 1 → 2 | yes → yes |  | a condition that a repeat can pass is the subject's `_UNAVAILABLE`, retryable, exit 2 |
| `DEMO_NOT_INITIALIZED` | `DEMO_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DISPATCH_ALREADY_ENDED` | `DISPATCH_CONFLICT` | merged | 2 → 2 | no → no | `ALREADY_ENDED` | one code said several refusals; each condition has its own code |
| `DISPATCH_END_IN_PROGRESS` | `DISPATCH_RUN_UNAVAILABLE` | renamed | 1 → 2 | yes → yes |  | a condition that a repeat can pass is the subject's `_UNAVAILABLE`, retryable, exit 2 |
| `DISPATCH_INVALID_ARGUMENT` | `DISPATCH_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DISPATCH_MANIFEST_MISMATCH` | `DISPATCH_MANIFEST_CORRUPT` | renamed | 2 → 2 | no → no |  | the error says its cause; the warning of the same situation keeps the name |
| `DISPATCH_MANIFEST_UNREADABLE` | `DISPATCH_MANIFEST_CORRUPT`, `DISPATCH_MANIFEST_DENIED`, `DISPATCH_MANIFEST_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the error says its cause; the warning of the same situation keeps the name |
| `DISPATCH_NOT_RUNNING` | `DISPATCH_CONFLICT` | merged | 2 → 2 | no → no | `NOT_RUNNING` | one code said several refusals; each condition has its own code |
| `DISPATCH_ROLE_REGIME_MISMATCH` | `DISPATCH_ROLE_CONFLICT` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DISPATCH_RUN_NOT_FOUND` | `DISPATCH_RUN_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `DIVERGENCE_ACCEPT_REFUSED` | `DIVERGENCE_DENIED`, `DIVERGENCE_CONFLICT` | split | 2 → 2 | no → no | `NOT_REVIEWER`, `SELF_ATTESTED`, `NOT_DIVERGENT` | one code said several refusals; each condition has its own code |
| `DIVERGENCE_INVALID_ARGUMENT` | `DIVERGENCE_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `DIVERGENCE_REFUSED` | `DIVERGENCE_INVALID` | renamed | 1 → 2 | no → no |  | a refusal of the gate is exit 2, by the condition of the violation |
| `EVIDENCE_APPROVAL_INVALID` | `EVIDENCE_APPROVAL_REQUIRED`, `EVIDENCE_APPROVAL_INVALID` | split | 2 → 2 | no → no | `MALFORMED`, `SIGNATURE_MISMATCH` | a missing approval member is `EVIDENCE_APPROVAL_REQUIRED`; the name stays for a malformed approval or a signature that does not verify |
| `EVIDENCE_BATCH_REFUSED` | `PROMOTION_INVALID` | renamed | 1 → 2 | no → no |  | the gate judges every record before the first write; the refused record is `PROMOTION_INVALID`, `field` `/<index>` |
| `EVIDENCE_BIND_REFUSED` | `EVIDENCE_BINDING_STALE`, `EVIDENCE_BINDING_INVALID`, `EVIDENCE_BINDING_NOT_FOUND`, `EVIDENCE_BINDING_DENIED`, `EVIDENCE_BINDING_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `EVIDENCE_CONTRACT_MISMATCH` | `EVIDENCE_CONTRACT_CONFLICT` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `EVIDENCE_FABRICATED` | `EVIDENCE_NOTE_INVALID` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `EVIDENCE_INVALID_ARGUMENT` | `EVIDENCE_ARGUMENT_INVALID`, `EVIDENCE_ARGUMENT_REQUIRED`, `EVIDENCE_ARGUMENT_CONFLICT`, `EVIDENCE_REQUIRED` | split | 2 → 2 | no → no |  | one code said several refusals; each condition has its own code |
| `EVIDENCE_REFUSED` | `EVIDENCE_REQUIRED`, `EVIDENCE_ARGUMENT_INVALID`, `TASK_NOT_FOUND`, `REPO_INVALID` | split | 2 → 2 | no → no |  | one code said several refusals; each condition has its own code |
| `EVIDENCE_REPORT_CONTRADICTION` | `EVIDENCE_REPORT_CONFLICT` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `EVIDENCE_SCENARIO_NOT_INDEXED` | `SCENARIO_INDEX_REQUIRED` | merged | 2 → 2 | no → no |  | one code for a scenario that has no index entry |
| `EVIDENCE_STORE_FAILED` | `ARTIFACTS_STORE_FAILED` | merged | 1 → 1 | yes → yes |  | merged into `ARTIFACTS_STORE_FAILED`: the record or batch is rolled back, retryable |
| `EVIDENCE_STORE_UNAVAILABLE` | `ARTIFACTS_STORE_UNAVAILABLE`, `ARTIFACTS_STORE_REQUIRED`, `CONFIG_INVALID` | split | 2 → 2 | yes → no, yes | `ARTIFACT_STORE` | the cause of the store failure is the code; the store is the artifact store |
| `FEATURE_EXISTS` | `FEATURE_EXISTS` | kept | 2 → 2 | no → no |  | unchanged |
| `FEATURE_OUTSIDE_SPEC_ROOTS` | `FEATURE_PATH_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FINDING_INTRODUCED_REQUIRED` | `FINDING_INTRODUCED_REQUIRED` | kept | 2 → 2 | no → no |  | unchanged |
| `FINDING_INVALID_ARGUMENT` | `FINDING_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FINDING_NOT_FOUND` | `FINDING_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `FINDING_REASON_REQUIRED` | `FINDING_REASON_REQUIRED` | kept | 2 → 2 | no → no |  | unchanged |
| `FINDING_RESOLUTION_REV_UNEXPECTED` | `FINDING_RESOLUTION_REV_CONFLICT` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FINDING_REVIEW_NOT_FOUND` | `FINDING_REVIEW_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `FINDING_SEQ_OCCUPIED` | `FINDING_EXISTS` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FINDING_STAGED` | `FINDING_CONFLICT` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FINDING_UNKNOWN_SCENARIO` | `SCENARIO_NOT_FOUND` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `FORMAT_VIOLATIONS` | `FORMAT_CHECK_FAILED` | renamed | 1 → 1 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `GATE_TASK_BLOCKED` | `TASK_EVIDENCE_REQUIRED` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `GATE_TASK_EVIDENCE_INVALID` | `TASK_EVIDENCE_INVALID` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `GATE_TASK_INVALID_ARGUMENT` | `TASK_ID_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `GATE_TASK_UNSUPPORTED` | `TASK_UNSUPPORTED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `GATE_VIOLATIONS` | `GATE_CHECK_FAILED` | renamed | 1 → 1 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `HOOKS_INSTALL_FAILED` | `HOOKS_INSTALL_INCOMPLETE`, `WRITE_FAILED` | split | 1 → 1 | no → no |  | the stop after work began is the subject's `_INCOMPLETE` code |
| `HOOKS_INSTALL_REFUSED` | `HOOKS_REPO_INVALID`, `HOOKS_FILE_CONFLICT`, `HOOKS_FILE_DENIED`, `HOOKS_FILE_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `HUMAN_ONLY` | `ACTOR_DENIED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `INGEST_FAILED` | `INGEST_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `INGEST_SOURCE_UNUSABLE` | `INGEST_SOURCE_INVALID` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `INIT_AGENTS_MD_CONFLICT` | `INIT_AGENTS_MD_CONFLICT` | kept | 2 → 2 | no → no |  | unchanged |
| `INIT_CONFIG_EXISTS` | `CONFIG_EXISTS` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `INIT_INVALID_ARGUMENT` | `INIT_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `INPUT_CONFLICT` | `INPUT_CONFLICT` | kept | 2 → 2 | no → no |  | unchanged |
| `INPUT_INVALID` | `INPUT_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `INPUT_TOO_LARGE` | `INPUT_TOO_LARGE` | kept | 2 → 2 | no → no |  | unchanged |
| `INTERNAL` | `INTERNAL` | kept | 1 → 1 | no → no |  | unchanged |
| `INVENTORY_ABORTED` | `INVENTORY_INCOMPLETE`, `INVENTORY_INVALID` | split | 1 → 1, 2 | no → no | `INVENTORY_INVALID`, `INVENTORY_FAILED` | the stop after work began is the subject's `_INCOMPLETE` code |
| `INVENTORY_FAILED` | `INVENTORY_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `INVENTORY_REFUSED` | `CONFIG_INVALID`, `CONFIG_DENIED`, `INVENTORY_INDEX_UNAVAILABLE` | split | 2 → 2 | no → no, yes | `SPECS` | one code said several refusals; each condition has its own code |
| `LAYOUT_MIGRATION_REQUIRED` | `LAYOUT_MIGRATION_REQUIRED` | kept | 2 → 2 | no → no |  | unchanged |
| `LEARN_DEMOTION_FAILED` | `STRATEGY_DEMOTION_FAILED` | renamed | 1 → 1 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `LEARN_EVALUATION_REJECTED` | `STRATEGY_EVALUATION_INVALID` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `LEARN_INVALID_ARGUMENT` | `STRATEGY_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `LEARN_INVALID_INPUT` | `STRATEGY_FILE_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `LEARN_PROMOTION_BLOCKED` | `STRATEGY_PROMOTION_INVALID` | renamed | 1 → 2 | no → no |  | a refusal before work began is exit 2 |
| `LEARN_PROMOTION_FAILED` | `STRATEGY_PROMOTION_FAILED` | renamed | 1 → 1 | no → no |  | nothing of the promotion is kept: `_FAILED`, named for its subject |
| `LEARN_ROLLBACK_FAILED` | `STRATEGY_ARGUMENT_INVALID`, `STRATEGY_VERIFIER_REQUIRED`, `CONFIG_DENIED`, `CONFIG_UNAVAILABLE`, `CONFIG_INVALID`, `STRATEGY_SIGNER_DENIED`, `STRATEGY_SIGNATURE_REQUIRED`, `STRATEGY_SIGNATURE_INVALID`, `STRATEGY_ROLLBACK_FAILED` | split | 1 → 1, 2 | no → no, yes | `POLICY` | one code said several refusals; each condition has its own code |
| `LEARN_SIGNATURE_UNREADABLE` | `STRATEGY_SIGNATURE_NOT_FOUND`, `STRATEGY_SIGNATURE_DENIED`, `STRATEGY_SIGNATURE_INVALID`, `STRATEGY_SIGNATURE_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `LEARN_STRATEGY_NOT_FOUND` | `STRATEGY_NOT_FOUND` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `LEARN_TRAJECTORY_NOT_FOUND` | `TRAJECTORY_NOT_FOUND` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `LEDGER_ARCHIVE_UNAVAILABLE` | `LEDGER_ARCHIVE_INVALID` | renamed | 2 → 2 | no → no |  | an archive that does not read as an archive is invalid; a repeat does not pass it |
| `LEDGER_COMPACT_FAILED` | `LEDGER_COMPACT_INCOMPLETE`, `REPO_DENIED`, `REPO_UNAVAILABLE`, `REPO_INVALID`, `WRITE_FAILED` | split | 1 → 1, 2 | no → no, yes |  | the stop after work began is the subject's `_INCOMPLETE` code |
| `MIGRATE_INDEX_FAILED` | `MIGRATION_INCOMPLETE` | merged | 1 → 1 | no → no | `INDEX` | the stop after work began is the subject's `_INCOMPLETE` code |
| `MIGRATE_PINS_FAILED` | `MIGRATION_INCOMPLETE` | merged | 1 → 1 | no → no | `PINS` | the stop after work began is the subject's `_INCOMPLETE` code |
| `MIGRATE_REFUSED` | `MIGRATION_INVALID`, `MIGRATION_CONFLICT`, `MIGRATION_DENIED`, `CONFIG_INVALID`, `MIGRATION_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `MIGRATE_STOPPED` | `MIGRATION_INCOMPLETE` | merged | 1 → 1 | no → no | `STOPPED` | the stop after work began is the subject's `_INCOMPLETE` code |
| `MIGRATE_UNCOMMITTED` | `MIGRATION_CONFLICT` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `NO_BRIEF` | `BRIEF_REQUIRED` | renamed | 2 → 2 | no → no |  | a refusal says its condition: a brief is required |
| `NO_COMMIT` | `COMMIT_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `OLD_BRIEF_FORMAT` | `BRIEF_MIGRATION_REQUIRED` | renamed | 2 → 2 | no → no |  | a refusal says its condition: the brief must be migrated first |
| `OLD_LAYOUT` | `LAYOUT_MIGRATION_REQUIRED` | merged | 2 → 2 | no → no |  | a refusal says its condition: the layout must be migrated first; it is the code `LAYOUT_MIGRATION_REQUIRED` already had |
| `PLAN_CORPUS_UNREADABLE` | `PLAN_CORPUS_INVALID`, `PLAN_CORPUS_DENIED`, `PLAN_CORPUS_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `PLAN_SOURCES_MISSING` | `PLAN_SOURCES_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `PLAN_STALE` | `PLAN_STALE` | kept | 2 → 2 | no → no |  | unchanged |
| `PLUGIN_SYNC_ERRORS` | `PLUGIN_SYNC_INCOMPLETE`, `WRITE_FAILED`, `REPO_INVALID` | split | 1 → 1, 2 | no → no |  | the stop after work began is the subject's `_INCOMPLETE` code |
| `PLUGIN_SYNC_FAILED` | `PLUGIN_REQUIRED`, `CONFIG_INVALID`, `CONFIG_DENIED` | split | 2 → 2 | no → no | `SPECS` | one code said several refusals; each condition has its own code |
| `POLICY_APPROVAL_FAILED` | `POLICY_APPROVAL_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `POLICY_APPROVAL_REFUSED` | `POLICY_REQUIRED`, `POLICY_INVALID`, `POLICY_DENIED`, `APPROVAL_INVALID`, `POLICY_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `POLICY_APPROVAL_UNREADABLE` | `POLICY_APPROVAL_CORRUPT`, `POLICY_APPROVAL_DENIED`, `POLICY_APPROVAL_UNAVAILABLE` | split | 1 → 2 | no → no, yes |  | the error says its cause (exit 2, was exit 1); the warning of the same situation keeps the name |
| `POLICY_CHANGED_SINCE_APPROVAL` | `POLICY_APPROVAL_STALE` | renamed | 1 → 2 | no → no |  | the error is `POLICY_APPROVAL_STALE`; the warning of `canon status` keeps the name |
| `PROMOTE_FAILED` | `PROMOTION_FAILED` | renamed | 1 → 1 | no → no |  | the promotion failed and nothing names a refusal as its reason: `_FAILED`, named for its subject |
| `PROMOTE_REFUSED` | `PROMOTION_INVALID`, `EVIDENCE_STALE` | split | 1 → 2 | no → no |  | a refusal of the gate is exit 2, by the condition of the violation |
| `PROMPT_BUNDLE_INVALID` | `PROMPT_BUNDLE_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `QUERY_FAILED` | `QUERY_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `QUERY_INVALID_ARGUMENT` | `QUERY_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `REGIME_KEY_INVALID` | `REGIME_KEY_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `RELAY_DIGEST_MISMATCH` | `RELAY_DIGEST_STALE` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `REPORT_FAILED` | `REPORT_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `REPORT_STALE` | `REPORT_CHECK_FAILED` | renamed | 1 → 1 | no → no | `STALE` | `report --check` answers drift as `REPORT_CHECK_FAILED`, exit 1, reason `STALE` |
| `REPO_UNREADABLE` | `REPO_DENIED`, `REPO_INVALID`, `CONFIG_INVALID`, `REPO_UNAVAILABLE` | split | 2 → 2 | no → no, yes | `TIERS` | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `REPO_WRITE_BUSY` | `REPO_LOCK_UNAVAILABLE` | renamed | 2 → 2 | yes → yes |  | a condition a repeat can pass is the subject's `_UNAVAILABLE`, retryable |
| `RETENTION_EXPORT_FAILED` | `RETENTION_EXPORT_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `RETENTION_EXPORT_REFUSED` | `RETENTION_EXPORT_DENIED`, `RETENTION_TIERS_DENIED`, `RETENTION_TIERS_UNAVAILABLE`, `RETENTION_TIERS_INVALID`, `RETENTION_TIERS_REQUIRED`, `RETENTION_TIERS_CORRUPT` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `RETENTION_PURGE_FAILED` | `RETENTION_PURGE_INCOMPLETE` | renamed | 1 → 1 | no → no |  | the stop after work began is the subject's `_INCOMPLETE` code |
| `RETENTION_PURGE_REFUSED` | `RETENTION_TIERS_UNAVAILABLE`, `RETENTION_TIERS_INVALID`, `RETENTION_TIERS_REQUIRED`, `RETENTION_TIERS_CORRUPT` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `RETRIEVE_FAILED` | `RETRIEVE_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `REVIEW_ARTIFACT_REFUSED` | `REVIEW_ARTIFACT_STALE`, `REVIEW_ARTIFACT_INVALID`, `REVIEW_ARTIFACT_NOT_FOUND`, `REVIEW_ARTIFACT_DENIED`, `REVIEW_ARTIFACT_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | one code said several refusals; each condition has its own code |
| `REVIEW_INVALID_ARGUMENT` | `REVIEW_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `REVIEW_SCENARIO_NOT_INDEXED` | `SCENARIO_INDEX_REQUIRED` | merged | 2 → 2 | no → no |  | one code for a scenario that has no index entry |
| `SCAFFOLD_INVALID_ARGUMENT` | `SCAFFOLD_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `SCENARIO_TAG_EXISTS` | `SCENARIO_TAG_EXISTS` | kept | 2 → 2 | no → no |  | unchanged |
| `SEARCH_INDEX_FAILED` | `SEARCH_INDEX_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `SEARCH_QUERY_EMPTY` | `SEARCH_QUERY_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `SELFTEST_FAILED` | `SELFTEST_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `SERIALIZE_FAILED` | `SERIALIZE_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `SKILLS_DRIFT` | `SKILLS_CHECK_FAILED` | renamed | 1 → 1 | no → no | `DRIFT` | the name follows `<SUBJECT>_<CONDITION>` |
| `SKILLS_FAILED` | `SKILLS_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `SKILLS_INVALID_ARGUMENT` | `SKILLS_ARGUMENT_INVALID`, `SKILLS_SOURCE_NOT_FOUND`, `CONFIG_INVALID` | split | 2 → 2 | no → no | `SKILLS` | one code said several refusals; each condition has its own code |
| `SPEC_ROOTS_UNREADABLE` | `SPEC_ROOT_INVALID`, `SPEC_ROOT_DENIED`, `SPEC_ROOT_UNAVAILABLE` | split | 2 → 2 | no → no, yes |  | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |
| `SPEC_ROOT_UNRESOLVED` | `SPEC_ROOT_REQUIRED` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `STOPPED_MIDWAY` | `INIT_INCOMPLETE`, `EVIDENCE_INCOMPLETE`, `FINDING_INCOMPLETE`, `DIVERGENCE_INCOMPLETE`, `STRATEGY_INCOMPLETE`, `ARTIFACTS_MOVE_INCOMPLETE` | gone | 1 → 1 | no → no |  | the reserved code is gone; each subject says its stop with its own `_INCOMPLETE` code and `reason` names the refusal that stopped it |
| `SUBJECT_ADOPT_REFUSED` | `SUBJECT_NOT_FOUND`, `CHANGE_NOT_FOUND`, `WRITE_DENIED`, `WRITE_INVALID`, `REPO_DENIED`, `REPO_INVALID` | split | 2 → 2 | no → no |  | one code said several refusals; each condition has its own code |
| `SUBJECT_EXISTS` | `SUBJECT_EXISTS` | kept | 2 → 2 | no → no |  | unchanged |
| `SUBJECT_GATE_VIOLATION` | `SUBJECT_APPROVAL_REQUIRED`, `EVIDENCE_STALE`, `LAYOUT_MIGRATION_REQUIRED`, `SUBJECT_INVALID` | split | 1 → 2 | no → no |  | a refusal of the gate is exit 2, by the condition of the violation |
| `SUBJECT_INVALID_ARGUMENT` | `SUBJECT_ARGUMENT_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `SUBJECT_INVALID_TRANSITION` | `SUBJECT_CONFLICT` | merged | 2 → 2 | no → no | `TRANSITION` | the name follows `<SUBJECT>_<CONDITION>` |
| `SUBJECT_NOT_FOUND` | `SUBJECT_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `SUBJECT_REASON_REQUIRED` | `SUBJECT_REASON_REQUIRED` | kept | 2 → 2 | no → no |  | unchanged |
| `SUBJECT_UNADOPT_REFUSED` | `SUBJECT_CONFLICT` | merged | 2 → 2 | no → no | `APPROVED_BRIEF`, `FLOW_TAGGED` | one code said several refusals; each condition has its own code |
| `TASK_NOT_FOUND` | `TASK_NOT_FOUND` | kept | 2 → 2 | no → no |  | unchanged |
| `TASK_ROW_NOT_FOUND` | `PLAN_DOCUMENT_INVALID` | renamed | 2 → 2 | no → no |  | a plan document whose task row cannot be used is `PLAN_DOCUMENT_INVALID` |
| `TIER_FAILED` | `TIER_INCOMPLETE`, `TIER_FAILED`, `TIER_UNAVAILABLE` | split | 1 → 1, 2 | no → no, yes |  | records moved before it stopped is `TIER_INCOMPLETE`; a tier that did not answer, or a read the system failed for a repeat to pass, before a record left is `TIER_UNAVAILABLE` (a refusal, exit 2, retryable); `TIER_FAILED` stays for any other run that failed before a record left its tier |
| `TRACE_NOT_FOUND` | `TRACE_NOT_FOUND`, `TRACE_CONFLICT` | split | 2 → 2 | no → no |  | a sha prefix that fits several commits is `TRACE_CONFLICT`; the name stays for no record |
| `TRACE_OPERAND_INVALID` | `TRACE_OPERAND_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `TYPED_ATOMS_INVALID` | `TYPED_ATOMS_INVALID` | kept | 2 → 2 | no → no |  | unchanged |
| `UNKNOWN_COMMAND` | `UNKNOWN_COMMAND` | kept | 2 → 2 | no → no |  | unchanged |
| `UNKNOWN_ROLE` | `ROLE_INVALID` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `UNKNOWN_SPEC_ROOT` | `SPEC_ROOT_NOT_FOUND` | renamed | 2 → 2 | no → no |  | the name follows `<SUBJECT>_<CONDITION>` |
| `UNVERIFIABLE` | `UNVERIFIABLE` | kept | 1 → 1 | no → no |  | unchanged |
| `USAGE` | `USAGE` | kept | 2 → 2 | no → no |  | unchanged |
| `WRITE_FAILED` | `WRITE_FAILED` | kept | 1 → 1 | no → no |  | unchanged |
| `WRITE_UNAVAILABLE` | `WRITE_DENIED`, `WRITE_INVALID` | split | 2 → 2 | no → no |  | the cause of the failure (denied, invalid, not found, unavailable) is the code, not `_UNREADABLE` |

Four lists gather the rows by what a caller does about them. Each is generated from the table's `kind`, `exit` and `0.36` cells and a test compares them.

- **Exit 1 → 2** (21 codes whose every new code is exit 2): `BRIEF_CHANGED_SINCE_APPROVAL`, `BRIEF_UNAPPROVED`, `CONTEXT_GIT_UNAVAILABLE`, `CONTEXT_OBJECT_CONFLICT`, `DASHBOARD_NOT_BUILT`, `DASHBOARD_PORT_IN_USE`, `DISPATCH_END_IN_PROGRESS`, `DIVERGENCE_REFUSED`, `EVIDENCE_BATCH_REFUSED`, `EVIDENCE_CONTRACT_MISMATCH`, `EVIDENCE_FABRICATED`, `EVIDENCE_REPORT_CONTRADICTION`, `GATE_TASK_BLOCKED`, `GATE_TASK_EVIDENCE_INVALID`, `INGEST_SOURCE_UNUSABLE`, `LEARN_EVALUATION_REJECTED`, `LEARN_PROMOTION_BLOCKED`, `POLICY_APPROVAL_UNREADABLE`, `POLICY_CHANGED_SINCE_APPROVAL`, `PROMOTE_REFUSED`, `SUBJECT_GATE_VIOLATION`. Six more codes change for some of their new codes only, because the new code of a refusal is exit 2 and the new code of a stop or of a check's answer is exit 1: `CONTEXT_PACK_TAMPERED`, `INVENTORY_ABORTED`, `LEARN_ROLLBACK_FAILED`, `LEDGER_COMPACT_FAILED`, `PLUGIN_SYNC_ERRORS`, `TIER_FAILED`.
- **Merged** (the old names on the right are one code now; read `reason` of the new code to tell them apart where the table gives one): `ARTIFACTS_STORE_FAILED` ← `EVIDENCE_STORE_FAILED`; `DISPATCH_CONFLICT` ← `DISPATCH_ALREADY_ENDED`, `DISPATCH_NOT_RUNNING`; `LAYOUT_MIGRATION_REQUIRED` ← `OLD_LAYOUT`; `MIGRATION_INCOMPLETE` ← `MIGRATE_INDEX_FAILED`, `MIGRATE_PINS_FAILED`, `MIGRATE_STOPPED`; `SCENARIO_INDEX_REQUIRED` ← `EVIDENCE_SCENARIO_NOT_INDEXED`, `REVIEW_SCENARIO_NOT_INDEXED`; `SUBJECT_CONFLICT` ← `SUBJECT_INVALID_TRANSITION`, `SUBJECT_UNADOPT_REFUSED`.
- **Split** (one old code is several codes; branch on each new code of its row): `ADAPTER_REFUSED`, `ARTIFACTS_MOVE_REFUSED`, `ARTIFACTS_STORE_FAILED`, `ARTIFACTS_STORE_UNREACHABLE`, `BRIEF_APPROVE_REFUSED`, `BRIEF_UNREADABLE`, `CONFIG_UNREADABLE`, `CONTEXT_PACK_TAMPERED`, `DISPATCH_MANIFEST_UNREADABLE`, `DIVERGENCE_ACCEPT_REFUSED`, `EVIDENCE_APPROVAL_INVALID`, `EVIDENCE_BIND_REFUSED`, `EVIDENCE_INVALID_ARGUMENT`, `EVIDENCE_REFUSED`, `EVIDENCE_STORE_UNAVAILABLE`, `HOOKS_INSTALL_FAILED`, `HOOKS_INSTALL_REFUSED`, `INVENTORY_ABORTED`, `INVENTORY_REFUSED`, `LEARN_ROLLBACK_FAILED`, `LEARN_SIGNATURE_UNREADABLE`, `LEDGER_COMPACT_FAILED`, `MIGRATE_REFUSED`, `PLAN_CORPUS_UNREADABLE`, `PLUGIN_SYNC_ERRORS`, `PLUGIN_SYNC_FAILED`, `POLICY_APPROVAL_REFUSED`, `POLICY_APPROVAL_UNREADABLE`, `PROMOTE_REFUSED`, `REPO_UNREADABLE`, `RETENTION_EXPORT_REFUSED`, `RETENTION_PURGE_REFUSED`, `REVIEW_ARTIFACT_REFUSED`, `SKILLS_INVALID_ARGUMENT`, `SPEC_ROOTS_UNREADABLE`, `SUBJECT_ADOPT_REFUSED`, `SUBJECT_GATE_VIOLATION`, `TIER_FAILED`, `TRACE_NOT_FOUND`, `WRITE_UNAVAILABLE`.
- **Gone**: `STOPPED_MIDWAY` (the reserved midway code; its stops are the `_INCOMPLETE` code of each subject: `INIT_INCOMPLETE`, `EVIDENCE_INCOMPLETE`, `FINDING_INCOMPLETE`, `DIVERGENCE_INCOMPLETE`, `STRATEGY_INCOMPLETE`, `ARTIFACTS_MOVE_INCOMPLETE`).

**Upgrade note: a script, hook, guide or dashboard that branches on an error code or an exit.** There is no alias: a branch on an old name matches nothing in 0.36, so every caller below is moved by the table above before it runs against 0.36.

- **Scripts and CI that read `error.code`.** Replace each old name with the new one of its row. A `renamed` row changes only the name (and the exit where the row says so). A `merged` row is one code now: a script that told two old codes apart reads `reason` (`DISPATCH_CONFLICT` with `ALREADY_ENDED` or `NOT_RUNNING`, `SUBJECT_CONFLICT` with `TRANSITION`, `APPROVED_BRIEF` or `FLOW_TAGGED`, `MIGRATION_INCOMPLETE` with `INDEX`, `PINS` or `STOPPED`). A `split` row is several codes: branch on each one the row lists, by what to do about it (fix a value `INVALID`, supply one `REQUIRED`, read the state `CONFLICT`, hand it to a person `DENIED`, check a name `NOT_FOUND`, wait `UNAVAILABLE`). A branch on `*_INVALID_ARGUMENT` reads `*_ARGUMENT_INVALID`; `HUMAN_ONLY` is `ACTOR_DENIED`; `UNKNOWN_ROLE` is `ROLE_INVALID`; `NO_COMMIT` is `COMMIT_REQUIRED`. A script that matched `STOPPED_MIDWAY`, which is gone, matches the `_INCOMPLETE` code of the command and reads `reason` as before, then `meta.next[0]` before it repeats anything. A script that ran `canon schema --error <old name>` gets `USAGE`, as for any name canon does not have.
- **Scripts and hooks that read the exit.** The 21 codes of the first list above are exit 2 now, because a command that refuses to start, or a gate that refuses a record or a transition, changed nothing: exit 2 is a refusal, exit 1 is a failure, a stop after work began (`<SUBJECT>_INCOMPLETE`) or a check command's negative answer (`GATE_CHECK_FAILED`, `FORMAT_CHECK_FAILED`, `BRIEF_CHECK_FAILED`, `SKILLS_CHECK_FAILED`, `REPORT_CHECK_FAILED`, `ADAPTER_AUTHORIZATION_FAILED`, `ADAPTER_VALIDATION_FAILED`, `CONTEXT_PACK_VERIFY_FAILED`, with the result in `data`). A script that waited for exit 1 from `subject move`, `gate promote`, `task done`, `evidence add`, `brief approve`, `strategy promote`, `strategy approval-payload`, `ingest plans`, `dispatch begin`, `dispatch end`, `divergence defer`, `divergence resolve`, `dashboard` or `context-pack add` waits for exit 2; the six codes of the mixed list are read by the new code, not by the old exit. A retry loop reads `retryable` of the new code: the `_UNAVAILABLE` codes are retryable (`DASHBOARD_PORT_UNAVAILABLE`, `DISPATCH_RUN_UNAVAILABLE`, `REPO_LOCK_UNAVAILABLE` and the rest), `ARTIFACTS_STORE_INCOMPLETE` is, and `EVIDENCE_STORE_FAILED`'s successor `ARTIFACTS_STORE_FAILED` is. A hook that treats every non-zero exit alike needs no change: the pre-commit hook `canon gate install-hooks` writes, the npm launcher and the eval scripts are of this kind.
- **Refusals carry `error.details`, not `data`.** A refusal has no `data`. The list it used to put in `data.refused` or in the lines of its message is `error.details[]`, one entry for each cause with its own `code`, the error itself being the first cause (a single cause has no `details`): `gate promote` (`data.refused`, one entry for each refused record), `subject move` and `task done` (the gate's causes, once lines of the message, now each with its code), `brief approve a b` (`data.refused`, one entry for each refused id) and an `evidence add --all-scenarios` batch (the record the gate refuses is `PROMOTION_INVALID` at `field` `/<index>`, and nothing is written). A script that read `data.refused` or `data.violations` of these refusals reads `error.details[]`; `gate check` and `format` stay exit 1 and keep `data.violations`.
- **Agent guides and prompts.** The guides of the binary (`canon skills show`), the skills it projects (`canon skills install`, `canon init`) and the reference documents say the new names and say exit 2 where a refusal is meant. A copy of a guide in a repository, and a prompt or `AGENTS.md` that quotes a code or says "exit 1 means the gate refused", is replaced by the table: a role reads the code's last words to know what to do (an `INVALID` value is fixed, a `REQUIRED` one supplied, an `UNAVAILABLE` one retried).
- **The dashboard and what reads its API.** The dashboard's pages and the code they read say the new names (`BRIEF_PAGE_STALE`, `DASHBOARD_REQUEST_INVALID`, `DASHBOARD_REQUEST_DENIED`, `BRIEF_CHECK_FAILED` with `BLOCKERS`, `BRIEF_INVALID` with `UNAPPROVABLE`); a client of its HTTP API that branches on `error.code` moves by the same rows. `DASHBOARD_PORT_UNAVAILABLE` is exit 2 and retryable, and `DASHBOARD_UNSUPPORTED` replaces `DASHBOARD_NOT_BUILT`.
- **Warnings keep their names.** `CONFIG_MISSING`, `CONFIG_UNREADABLE`, `DISPATCH_MANIFEST_MISMATCH`, `DISPATCH_MANIFEST_UNREADABLE`, `POLICY_APPROVAL_UNREADABLE` and `POLICY_CHANGED_SINCE_APPROVAL` are also names of warnings in `meta.warnings` (spec 7.2.1 applies a condition to `error.code` only); the table's rows are the errors.

**Fifty error codes take the name `<SUBJECT>_<CONDITION>`** (`canon-0-36-codes-rename`, scenarios `atip.codenames.01-09`). The contract's rule (atip/1 spec 7.2, `L1.code-names` for a tool that declares 1.3 or later) names a code by what it is about and the condition it reports, so a caller that meets a code it does not know reads the exit and the next action from the name's last words. These codes change their name only: the exit, `retryable`, meaning, `field` and fix of each are the ones it had, and the old name is in no registry view, no output and no guide (there is no alias). A call that raised the old name raises the new one. Where several old codes became one new code, or the old name says a situation, the situation is the `reason` of the new code (registered under it, and printed in `error.reason`). `canon schema --error <old name>` is refused as any unknown name is: `USAGE`, `field` `--error`.

Not renamed here: the warning `CONFIG_MISSING` of `canon status` keeps its name (only the error `CONFIG_MISSING` is now `CONFIG_REQUIRED`). Every other code that did not follow the rule was renamed, split or reclassified by the changes below; the replacement table above has a row for each of the 179 codes of 0.35.

A caller that branches on a code replaces the old name with the new one from the table; a caller that read the exit of the old name reads the same exit from the new one. The skills, the website pages (`cli`, in both languages), the dashboard sources, the eval scripts and the scenarios say the new names, and `atip_l0_27` and `atip_codenames_06` fail when one of them spells an old name.

**21 codes changed from exit 1 to exit 2, and a refusal carries no `data`** (the count is the number of old codes in the replacement table above whose exit column reads `1 → 2`, and the table is the truth; the brief said 20) (`canon-0-36-codes-exit`, scenarios `atip.codeexit.01-12`). A command that refuses to start, or a gate that refuses a record or a transition, changed nothing and says so with exit 2, the code of the condition, and no `data`. The list a refusal used to put in `data.violations` or `data.refused` is `error.details[]`, one entry for each cause with its own `code` (the error itself is the first cause; a single cause has no `details`). A gate names the condition, not the gate: a missing approval, review or evidence is `SUBJECT_APPROVAL_REQUIRED`, stale evidence is `EVIDENCE_STALE`, a ledger in an old layout is `LAYOUT_MIGRATION_REQUIRED`, and any other rule is `<TARGET>_INVALID` (`PROMOTION`, `STRATEGY_PROMOTION`, `DIVERGENCE`, `SUBJECT`). Only the codes canon raises are registered: `gate promote` meets only `malformed-evidence` records, so it has `PROMOTION_INVALID` and no `PROMOTION_APPROVAL_REQUIRED`; the strategy gate judges statistics, so it has `STRATEGY_PROMOTION_INVALID` and no `STRATEGY_APPROVAL_REQUIRED`; `DIVERGENCE_INVALID` has no `DIVERGENCE_APPROVAL_REQUIRED`.

A check command's negative answer stays exit 1 with its result in `data`: `adapter authorize` (`ADAPTER_AUTHORIZATION_FAILED`), `adapter validate` (`ADAPTER_VALIDATION_FAILED`, `data` is `{valid: false, problem}`), `report check` (`REPORT_CHECK_FAILED` with reason `STALE`), and `context-pack verify` (`CONTEXT_PACK_VERIFY_FAILED`, `data` is `{id, verified: false}`). A command that reads a changed pack and is not `verify` refuses with `CONTEXT_PACK_CORRUPT` (exit 2).

An evidence batch (`evidence add --all-scenarios`) judges the promotion gate of every record before the first write: a record the gate refuses is exit 2, `PROMOTION_INVALID`, `field` `/<index>`, nothing written, and the stage-then-delete rollback is gone (`EVIDENCE_BATCH_REFUSED` no longer exists). A refusal found while the records are promoted, which the first judgement makes unexpected, is `BATCH_INCOMPLETE` (exit 1). `canon brief approve a b` that refuses several ids before any write is exit 2 with one `details` entry for each id, and one that stops after some ids were written is `BATCH_INCOMPLETE`. A command that staged a record and whose promotion the gate then refused is the `_INCOMPLETE` code of its subject (`EVIDENCE_INCOMPLETE`, `FINDING_INCOMPLETE` or `DIVERGENCE_INCOMPLETE`; exit 1, reason `PROMOTION_INVALID`; the record stays staged), and `canon strategy promote` that demoted a strategy and was then blocked is `STRATEGY_INCOMPLETE` with reason `STRATEGY_PROMOTION_INVALID`. `canon ingest plans` judges every source before it persists: a source that holds malformed constructs and none that parses is exit 2, `INGEST_SOURCE_INVALID`, no `data` (`data.nonCleanSources` is gone), and nothing is written, not even by the well-formed sources of the same run.

The rows of the replacement table whose exit column reads `1 → 2` are the codes that changed from exit 1 to exit 2: 21 old codes (`CONTEXT_OBJECT_CONFLICT` keeps its name and changes its exit; `CONTEXT_PACK_TAMPERED` changes for every reader but `context-pack verify`; the table's list names them). A script that waited for exit 1 from `subject move`, `gate promote`, `task done`, `evidence add`, `brief approve`, `strategy promote`, `ingest plans`, `dashboard` or `context-pack add` reads exit 2 now; the shipped pre-commit hook, the npm launcher and the eval scripts treat every non-zero exit alike and need no change. `POLICY_CHANGED_SINCE_APPROVAL` is a warning's name and stays; only the error is `POLICY_APPROVAL_STALE`. `DASHBOARD_PORT_UNAVAILABLE` and `DISPATCH_RUN_UNAVAILABLE` are retryable; the other codes of this table are not.

**Twenty-six `*_REFUSED`, `*_INVALID_ARGUMENT` and like codes are split by condition** (`canon-0-36-codes-refusals`, scenarios `atip.codesplit.01-…`). A code that said several refusals with one name says each with the code of its condition, and the reason names what differs inside one condition. A refusal is exit 2 and carries no `data`; the one exit that changes is `strategy rollback`'s signature refusal (1 → 2). The code tells the caller what to do: fix a value (`INVALID`), supply one (`REQUIRED`), read the state (`CONFLICT`), hand the decision to a person (`DENIED`), check a name (`NOT_FOUND`), or wait (`UNAVAILABLE`). A constraint's code follows its kind: `requires` and `atLeastOne` are `REQUIRED`, `forbids` and `atMostOne` are `CONFLICT`, a value that is wrong or empty is `INVALID`. `brief approve` that refuses several ids answers with the first refused id's code and one `error.details` entry for each id; `data.refused` no longer exists, and the dashboard page reads `error.details`.

`CHANGE_NOT_FOUND` is new: the table of the brief had no code for an adopt of a change that does not exist, and a name that is not found is `NOT_FOUND`. `EVIDENCE_CONFLICT` of the brief's table is not registered: no call site refuses an evidence record for contradicting evidence already recorded. `ADAPTER_FILE_INVALID` names `canon adapter validate` in its `fix`, which answers the same situation with exit 1 and its result in `data`; `ARTIFACTS_BLOB_CORRUPT` names `canon artifacts verify` the same way. The skills, the scenarios and the dashboard say the new names.

**Fifteen `*_UNREADABLE` and like codes say their cause** (`canon-0-36-codes-stored`, scenarios `atip.codestored.01-13`). A failure to read a file or state is told by what is wrong: the system refuses access (`DENIED`), a file a person edits is wrong or a path the caller gave is no file or no directory (`INVALID`), a path the caller named is not there (`NOT_FOUND`), state canon wrote is broken (`CORRUPT`), and only an operating-system error a repeat can pass is `UNAVAILABLE`, the one retryable code of these. A target that cannot be written is `WRITE_DENIED` (read-only, no permission) or `WRITE_INVALID` (its directory is missing or no directory), both known before anything changed. The one exit that changes is the policy approval file: `POLICY_APPROVAL_UNREADABLE` was exit 1, a broken one is `POLICY_APPROVAL_CORRUPT` and an unreadable one `POLICY_APPROVAL_DENIED`, both exit 2, and `--override-reason` still passes neither. `CONFIG_UNREADABLE`, `DISPATCH_MANIFEST_MISMATCH`, `DISPATCH_MANIFEST_UNREADABLE` and `POLICY_APPROVAL_UNREADABLE` stay as the names of warnings; only the error has a new code. A ledger record that does not parse has no code: every reader skips it and `status` warns (`LEDGER_RECORDS_UNREADABLE`), so no command refuses on one.

Also split by cause with this change: `ARTIFACTS_BLOB_CORRUPT` is only a stored blob whose content is broken (a blob that cannot be read is `ARTIFACTS_BLOB_DENIED`, `ARTIFACTS_STORE_INVALID` or `ARTIFACTS_STORE_UNAVAILABLE`; one that another process rewrites while it is uploaded is `ARTIFACTS_MOVE_INCOMPLETE` (reason `ARTIFACTS_BLOB_CORRUPT`) once blobs were uploaded and `ARTIFACTS_BLOB_CORRUPT` before any was, as the paragraph below says); `policy approve` on a policy this user may not read is `POLICY_DENIED`; a purge or export that cannot read a file the tiers need is `RETENTION_TIERS_DENIED`, a wrong path `RETENTION_TIERS_INVALID`, a tier that is not attached `RETENTION_TIERS_REQUIRED`, a stored object that does not decode `RETENTION_TIERS_CORRUPT`, and only a backend that is down or an error a repeat can pass is `RETENTION_TIERS_UNAVAILABLE`. A situation that gives a check's exit-1 answer in one command and a refusal in another (`ARTIFACTS_BLOB_CORRUPT` and `artifacts verify`, `CONTEXT_PACK_CORRUPT` and `context-pack verify`) is linked in the `fix` text of the refusal, not by a machine link. An operating-system error a repeat can pass is told by the subject's own `UNAVAILABLE` code, which the next paragraph lists.

**A read the system fails for a repeat to pass is its subject's `_UNAVAILABLE`** (`canon-0-36-codes-stored`, scenario `atip.codestored.11`; the contract author's 1.3 rule: `INVALID` is only a value the caller gave, `UNAVAILABLE` is the operating-system error a repeat can pass). Fourteen codes are new, each exit 2 and retryable, each the sibling of the subject's `*_DENIED`: an `EIO`, an interrupted or a timed-out read no longer reads as an invalid file. A refused read keeps its `*_DENIED` and a directory in the file's place its `*_INVALID`.

| A read that fails with `EIO` (or an interrupted or timed-out call) in | was | now |
|---|---|---|
| `canon.yaml` or a policy file, on every command that reads the config (and the read of the `artifact_store:` section) | `CONFIG_INVALID` | `CONFIG_UNAVAILABLE` |
| the repository or its ledger | `REPO_INVALID` | `REPO_UNAVAILABLE` |
| a brief (`brief show`, `brief check`, `brief approve`) | `BRIEF_INVALID` | `BRIEF_UNAVAILABLE` |
| a detached signature (`strategy promote`, `strategy rollback`) | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_SIGNATURE_UNAVAILABLE` |
| a spec root directory of canon.yaml (`brief check` of a building change reads it) | `SPEC_ROOT_INVALID` | `SPEC_ROOT_UNAVAILABLE` |
| `.canon/policy.yaml` (`policy approve`) | `POLICY_INVALID` | `POLICY_UNAVAILABLE` |
| `.canon/policy.approval.json` (`subject move` to shipped, or a reopen) | `POLICY_APPROVAL_CORRUPT` | `POLICY_APPROVAL_UNAVAILABLE` |
| a dispatch manifest (`dispatch end` and the commands that attribute to a run) | `WRITE_FAILED` (exit 1) | `DISPATCH_MANIFEST_UNAVAILABLE` (exit 2) |
| a plan document (`task done`, `dispatch begin`, `evidence add --task`) | `PLAN_CORPUS_INVALID` | `PLAN_CORPUS_UNAVAILABLE` |
| an adapter response file (`adapter validate`, `adapter authorize`) | `ADAPTER_FILE_INVALID` | `ADAPTER_FILE_UNAVAILABLE` |
| a hook file (`gate install-hooks`) | `HOOKS_FILE_CONFLICT` | `HOOKS_FILE_UNAVAILABLE` |
| a `--report` or `--file` to bind (`evidence add`) | `EVIDENCE_BINDING_INVALID` | `EVIDENCE_BINDING_UNAVAILABLE` |
| a review artifact (`review scenario`, `review change`) | `REVIEW_ARTIFACT_INVALID` | `REVIEW_ARTIFACT_UNAVAILABLE` |
| the files of `migrate`'s preview | `MIGRATION_DENIED` | `MIGRATION_UNAVAILABLE` |

A write target that cannot be written keeps `WRITE_DENIED` and `WRITE_INVALID`: a check of a target before the work is no read that a repeat passes, and the 0.35 `WRITE_UNAVAILABLE` stays replaced.

**The review of `canon-0-36-codes-stored` found nine more places where the cause was told wrongly** (scenarios `atip.codestored.02`, `03`, `05`, `07`, `12`, `13`). Each is fixed and proved by a call of the binary:

| Call | before | now |
|---|---|---|
| `artifacts move --commit`, a blob another process rewrites after blobs were uploaded | `ARTIFACTS_STORE_UNAVAILABLE` (exit 2, retryable), after the uploads; the same `--plan-digest` then answers `PLAN_STALE` | `ARTIFACTS_MOVE_INCOMPLETE` (exit 1, not retryable), reason `ARTIFACTS_BLOB_CORRUPT` (also for an object in the store that does not verify; the code of the read error for a blob that cannot be read), `data` what was uploaded, `meta.next` the read of the state; the uploads stay, no local blob is removed, canon.yaml is unchanged |
| the same race before anything was uploaded | `ARTIFACTS_STORE_UNAVAILABLE` | `ARTIFACTS_BLOB_CORRUPT` (exit 2): nothing was written |
| `artifacts move`, a store directory that is a symlink or a regular file | `ARTIFACTS_STORE_UNAVAILABLE` (retryable) | `ARTIFACTS_STORE_INVALID` |
| `artifacts move`, a store directory this user may not enter | `ARTIFACTS_STORE_INVALID` | `ARTIFACTS_STORE_DENIED` (**new**) |
| an operating-system error that is not one a repeat can pass (`Cause::Other`, a missing path, a wrong kind of path) in any helper of `read_cause` | `UNAVAILABLE` in the artifact store | `INVALID`; `UNAVAILABLE` is only `EIO`, an interrupted, timed-out or would-block call |
| a dispatch manifest that is not UTF-8 text or is a directory, or sits in a `.canon/dispatch` this user may not enter | `WRITE_FAILED` (exit 1) | `DISPATCH_MANIFEST_CORRUPT` (not UTF-8, a directory) or `DISPATCH_MANIFEST_DENIED` (the directory), exit 2, judged before any write |
| a dispatch manifest at mode 000 | `WRITE_DENIED` (the writability check came first) | `DISPATCH_MANIFEST_DENIED` |
| a record kind with no `routing:` entry in canon.yaml (`change new`, and every command that builds the tiers) | `REPO_INVALID` | `CONFIG_INVALID`, reason `TIERS` (**new** reason) |
| a malformed `specs:` section, in `brief check` of a building change | `SPEC_ROOT_INVALID` | `CONFIG_INVALID`, reason `SPECS`, as `inventory sync` says it |
| a spec root directory this user may not read, or that is a file (`brief check` of a building change) | `SPEC_ROOT_DENIED` was unreachable | `SPEC_ROOT_DENIED`, `SPEC_ROOT_INVALID`: the codes name the directory on disk |
| canon.yaml that is a directory | `CONFIG_REQUIRED` | `CONFIG_INVALID` |
| a change directory this user may not enter (`brief show`, `brief check`, `brief approve`) | `BRIEF_NOT_FOUND` | `BRIEF_DENIED` |
| `purge` or `export`, a tier that is not attached | `RETENTION_TIERS_UNAVAILABLE` (retryable) | `RETENTION_TIERS_REQUIRED` (**new**, not retryable) |
| `purge` or `export`, a stored Parquet object that does not decode | `RETENTION_TIERS_INVALID` or `RETENTION_TIERS_UNAVAILABLE` | `RETENTION_TIERS_CORRUPT` (**new**) |
| a ledger record that does not parse | `LEDGER_CORRUPT` (registered, never answered) | no code: `LEDGER_CORRUPT` is removed; readers skip the record and warn |
| `migrate`, a scratch directory that is no directory or a record it cannot use | `MIGRATION_DENIED` | `MIGRATION_INVALID` (`MIGRATION_DENIED` stays for a refused call) |

**The review of `canon-0-36-codes-refusals` found seven places where a refusal had the wrong code or the wrong words** (scenarios `atip.codesplit.01-07`, `report.dashboard.14`, `skills.install.55`). Each is fixed and proved by a call of the binary:

| Call | before | now |
|---|---|---|
| `evidence approval-payload --task <a task that names no task>` | `EVIDENCE_INVALID`, the hint to run `canon evidence add` again | `TASK_NOT_FOUND` (`PLAN_SOURCES_REQUIRED`, or the plan document's own code), the same as `evidence add`, with the hint of the task |
| a `--surface-ref` that gets past the argument validator, in `evidence approval-payload` and in `evidence add` with an approval | `EVIDENCE_INVALID` | `EVIDENCE_ARGUMENT_INVALID`, field `--surface-ref`, judged before any state is read |
| `evidence approval-payload`, a commit whose changed paths git cannot derive | `EVIDENCE_INVALID` | `REPO_INVALID` (`REPO_DENIED` or `REPO_UNAVAILABLE` by the cause) |
| `EVIDENCE_INVALID`, `evidence approval-payload`'s hint | a code that matched no call site | no longer a code; its hint names `canon evidence approval-payload` |
| `strategy rollback`, a blank `--reason` or `--actor` | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_ARGUMENT_INVALID`, field `--reason` or `--actor` |
| `strategy rollback`, a policy with no `approval.allowed_signers` | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_VERIFIER_REQUIRED` (**new**) |
| `strategy rollback`, an allowed-signers file or policy that cannot be used | `STRATEGY_SIGNATURE_INVALID` | `CONFIG_DENIED`, `CONFIG_UNAVAILABLE`, or `CONFIG_INVALID` with the reason `POLICY` |
| `strategy rollback`, an actor the allowed-signers file does not list | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_SIGNER_DENIED` (**new**) |
| `strategy rollback`, an empty signature file | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_SIGNATURE_REQUIRED` (**new**) |
| `strategy rollback`, a signature that does not verify | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_SIGNATURE_INVALID`, unchanged: the one condition the code names |
| `gate install-hooks`, a hook file this user may not read | `WRITE_DENIED` (the unreadable file was read as empty) | `HOOKS_FILE_DENIED` (`HOOKS_FILE_UNAVAILABLE` for an error a repeat can pass), before anything is written |
| `plugin sync` | named `INVENTORY_INDEX_UNAVAILABLE` among its errors, with no index lock to wait for | does not name it: `plugin sync` takes no index lock |
| `inventory sync` while another process holds the index | `INVENTORY_INDEX_UNAVAILABLE`, the hint `fix the problems the message names` | the same code, the hint says to wait for the other process |
| `subject adopt` and `subject unadopt`, a subject or change that does not exist | the hint `fix what the message names` | the hint says to author the subject (`canon subject new`) or import the change (`canon ingest plans`), or to check the id |
| `canon schema --error APPROVAL_INVALID` | read as `brief approve`'s `--by` or `--note` only | names `--approver` and `--note` of `brief approve` and `--approver` of `policy approve` |

**`--help --json` and `--version --json` are refused** (`canon-0-36-help-json`, scenarios `atip.helpjson.01-09`, atip/1 spec 4.4.1). `--help` is text for people and `canon schema` is the machine description, so a call that asks for JSON and for help or the version no longer gets text: it gets the failure envelope, exit 2, `USAGE`, and a `hint` that names what to run. The path is resolved first, so an unknown word still answers `UNKNOWN_COMMAND`, wherever the flag sits. The rule does not wait for the 1.4 declaration: a 1.2 tool may answer `--help --json` with the `schema` document or with a refusal (4.4.1).

| Call | 0.35 | now |
|---|---|---|
| `canon finding close --help --json` (or `-h`, with `--json` before or after) | the text help on stdout, exit 0 | exit 2, `USAGE`, `field` `--help`, `hint` `canon schema finding close --json`, `meta.command` `finding close` |
| `canon finding --help --json` | the text help, exit 0 | `field` `--help`, `hint` `canon schema finding --json` |
| `canon --help --json` | the text help, exit 0 | `field` `--help`, `hint` `canon schema --json` |
| `canon --version --json` (or `-V`; also after a group or a command) | `canon 0.35.0`, exit 0 | exit 2, `USAGE`, `field` `--version`, `hint` `canon --version` |
| `canon nosuch --help --json`, `canon nosuch --version --json` | `UNKNOWN_COMMAND` | `UNKNOWN_COMMAND`, unchanged |
| `canon --help`, `canon -h`, `canon --version`, `canon -V`, `canon help finding` (no `--json`) | text, exit 0 | unchanged |
| `canon search -- --help --json` (the words after `--` are values) | no help request | unchanged |

**Upgrade note:** a caller that read the machine description from `--help --json` read text. Run the `hint` instead: `canon schema <command> --json`. The version is `meta.toolVersion` of every answer. Nothing else prints differently, and the text help keeps its first line (`canon schema --json` and `canon skills show`). The guides, the website and the eval scripts never recommended `--help --json`; `atip.helpjson.09` fails if one starts to.

**`--input` follows the 1.3 rules of atip/1 and refuses `[]`** (`canon-0-36-input-1-3`, scenarios `atip.input13.01-13`, spec 6.9, 10.5, 10.7, 10.11). The rules the 0.35 work already met are now proved by one test each (`atip_input13_01` to `_10`, `_13`); the one change is the empty array.

| Rule | Behaviour (as in 0.35, now tested) |
|---|---|
| Step 3 reads argv alone | `canon finding close add-login --input '{"round":1,"seq":1,"disposition":"fixed"}'` passes: a document gives the required options, argv the operand. An unknown option or a malformed value on argv is its usual `USAGE`; an argument that differs from the document after normalisation is `INPUT_CONFLICT` at the document's pointer (`/round`, `/operands`, in a batch `/1/round`); what neither gives is missing after the merge |
| Batch order | every item's checks that read no state run first (a fault in the last item is exit 2 at `/<last>/…`, no item ran); then the items run one at a time and the first failure stops the batch: exit 1 `BATCH_INCOMPLETE` at `/<index>`, the later items `skipped`, and the failed item's own `error` code says by its exit whether it had an effect (2: none) |
| Integers | ±9007199254740991 is the range; 9007199254740992 and beyond are `INPUT_INVALID` (`INVALID_VALUE`, `field` the value's pointer, `received` as written) as a number and as a string, and `USAGE` at the option on argv |
| Next page | the `meta.next` arguments as they stand; only `--limit` (`--all`) and `--fields` change. A changed filter, an environment value that changed, or an argument added that states the default (`--repo .`) is `CURSOR_INVALID` (`ARGUMENTS_CHANGED`) at `--cursor`: the contract leaves the explicit default to the tool, and canon keeps binding it. The guide says so |
| Several problems | `error.field` is the first `error.details` entry's, and `details` lists every problem in the order the document wrote its keys; one problem has no `details` |

| Call | 0.35 | now |
|---|---|---|
| `canon evidence add --input '{"artifact":[]}'` (or `[]` for any repeatable option: `--surface-ref`, `--report`, `--report-case`, `brief approve --digest`, `finding add --scenario`, `review … --artifact`) | read as no `artifact`: the call went on | exit 2 `INPUT_INVALID`, `reason` `INVALID_VALUE`, `field` `/artifact`, `hint` "write none by omitting the key"; nothing is written |
| `[]` for an option that is not repeatable, or as `operands` | `INPUT_INVALID` `INVALID_VALUE` | unchanged |

**Upgrade note:** a document that sent `"artifact": []` to mean none must leave the key out. The contract (10.5) allows either reading of `[]` and canon chooses the refusal, because a caller that wrote `[]` meant something and the empty reading hides it. In a batch the pointer carries the index (`/0/artifact`). The checker at `--contract 1.3` (the fixture with `contractVersion` `1.3`) passes every `L2.input-*` and `L2.batch-*` row on canon; the rows that still fail there are `L0.contract-version` (canon declares 1.2 until `canon-0-36-claim-1-4`) and `L1.code-names` (the code renames of `canon-0-36-codes-table`).

**A command that stopped after it did some of its work says so with its subject's one `<SUBJECT>_INCOMPLETE` code, and the reserved `STOPPED_MIDWAY` is gone** (`canon-0-36-codes-incomplete`, scenarios `atip.midway.01-14` and `atip.incomplete.01-12`; atip/1 spec 7.2.2, 7.2.3, 8.3.2; issue #135). 0.35 said a stop after an earlier step made its effects with the reserved `STOPPED_MIDWAY` and the refusal's code as its `reason`, and said a stop of the commands that move, delete, compact or index with names that ended in `_FAILED`, `_ABORTED`, `_ERRORS` or `_STOPPED` and exit 1 beside the same exit for a failure that kept nothing, so a caller could not tell whether to read what was done or to run the command again. Now `INCOMPLETE` is a command that ran, stopped with work left undone and kept what it did, and `FAILED` is a work that failed whole or was rolled back; every call site of an exit-1 code was read for what it leaves behind (the audit table of `tests/atip_incomplete.rs`). Each `_INCOMPLETE` code is exit 1 and leads `meta.next` with a command that reads what was done (`canon status --json`, `canon artifacts verify --json`, or the preview of the same call when the call writes nothing in a preview); it is retryable only where the same call resumes (`ARTIFACTS_STORE_INCOMPLETE`), and a commit that was planned (`artifacts move`, `purge`, `ledger compact`, `tier age`) answers `PLAN_STALE` to the same `--plan-digest` after it stopped: preview again. `schema --errors` does not list `STOPPED_MIDWAY` and no source says it.

`CHANGE_ADOPTION_INCOMPLETE` and the batch's `BATCH_INCOMPLETE` keep their names (the former now carries the reason `WRITE_FAILED`). Every `_INCOMPLETE` code has reasons: the code of the refusal a later step met, or, where there is none to name, the code of the step that failed. One `_INCOMPLETE` code per subject: a command lists at most one of its own. A refusal of the gate before anything is written stays exit 2 (`PROMOTION_INVALID` of `gate promote`); only a refusal after the record was staged is `_INCOMPLETE`. A batch element that stops so is `failed` with its own `_INCOMPLETE` code and reason, and the batch is `BATCH_INCOMPLETE`.

| Call | 0.35 | now |
|---|---|---|
| `artifacts move --commit`, the object store stops answering after blobs were uploaded | `ARTIFACTS_STORE_FAILED` (retryable) | `ARTIFACTS_MOVE_INCOMPLETE` (not retryable), reason `ARTIFACTS_STORE_UNAVAILABLE`, `data` what was uploaded; the same `--plan-digest` is `PLAN_STALE`; with nothing uploaded yet it stays `ARTIFACTS_STORE_FAILED` |
| `artifacts move --commit`, a blob another process rewrites after blobs were uploaded | `STOPPED_MIDWAY`, reason `ARTIFACTS_BLOB_CORRUPT` | `ARTIFACTS_MOVE_INCOMPLETE`, reason `ARTIFACTS_BLOB_CORRUPT` (and `ARTIFACTS_STORE_DENIED`, `ARTIFACTS_STORE_INVALID`, `ARTIFACTS_STORE_UNAVAILABLE` for a blob that cannot be read after uploads) |
| `artifacts store` stops after a blob was stored | `ARTIFACTS_STORE_FAILED` | `ARTIFACTS_STORE_INCOMPLETE`, retryable: the same call stores the rest |
| `gate install-hooks`, the first hook file cannot be written | `HOOKS_INSTALL_FAILED` | `WRITE_FAILED`: one write that kept nothing |
| `ledger compact` over a ledger directory this user may not read (or its preview) | `LEDGER_COMPACT_FAILED` | `REPO_DENIED` (exit 2): no version moved |
| `inventory sync` (or its `--dry-run`) on a corpus with violations, one root | `INVENTORY_ABORTED` (exit 1) | `INVENTORY_INVALID` (exit 2, the violations in `error.details`): nothing was indexed, so nothing is incomplete; with an earlier root indexed by the commit, `INVENTORY_INCOMPLETE` |
| `tier age --commit` | `TIER_FAILED` for every failure | `TIER_INCOMPLETE` when records already moved (the plan's moves are counted again), `TIER_FAILED` when none did |

**Upgrade note:** a script that matched `STOPPED_MIDWAY` matches the `_INCOMPLETE` code of the command now and reads `reason` as before; a script that matched a `*_FAILED`, `*_ABORTED`, `*_ERRORS` or `*_STOPPED` name of the replacement table reads `meta.next[0]` (the read of what was done) before it repeats anything, and treats the `retryable` of the registry as the answer to whether to repeat it.

**A reason belongs to one code, is registered under it, and never changes the exit or `retryable`** (`canon-0-36-code-reasons`, scenarios `atip.reasons.01-14`; atip/1 spec 7.6 and 15.3, the contract author's 1.3 rules, issue #135 section 5). Where several next actions share one code, the `reason` says which: `{reason, meaning, fix}`, registered under the code, upper-case words and underscores, unique inside the code, and the same name may stand under another code (`BLOCKERS` is a reason of both `BRIEF_CHECK_FAILED` and `BRIEF_INVALID`). A `reason` is never in the place of a code and never changes the exit or `retryable` of its code (a different `retryable` is a different code: `ARTIFACTS_STORE_UNAVAILABLE` is retryable, `ARTIFACTS_STORE_REQUIRED` is not; `PROMOTION_INVALID` is exit 2, `PROMOTION_FAILED` exit 1). The names the contract resolved by namespace stay: `EXPIRED` (`CURSOR_INVALID`), `STALE` (`REPORT_CHECK_FAILED`), `UNREADABLE` (`INPUT_INVALID`). A debug build refuses to answer a `reason` its code does not register, or an exit or `retryable` that is not the registry row's, so every test that runs the binary proves both. `canon schema --error <CODE> --json` lists the reasons of a code with the `fix` of each.

| Code | Reasons now | New | Renamed | Gone |
|---|---|---|---|---|
| `BRIEF_CHECK_FAILED` | `BLOCKERS` | | | |
| `BRIEF_INVALID` | `BLOCKERS`, `UNAPPROVABLE`, `UNREADABLE` | `UNREADABLE` | | |
| `CONFIG_INVALID` | `ARTIFACT_STORE`, `CANON_YAML`, `DASHBOARD`, `POLICY`, `SKILLS`, `SPECS`, `TIERS` | `CANON_YAML` | | |
| `CONTEXT_INPUT_INVALID` | `SECRET` | | | |
| `DISPATCH_CONFLICT` | `ALREADY_ENDED`, `NOT_RUNNING` | | | |
| `DIVERGENCE_CONFLICT` | `NOT_DIVERGENT` | | | |
| `DIVERGENCE_DENIED` | `NOT_REVIEWER`, `SELF_ATTESTED` | | | |
| `INIT_INCOMPLETE` | `CONFIG_INVALID`, `SKILLS_ARGUMENT_INVALID`, `SKILLS_SOURCE_NOT_FOUND` | | `SKILLS_INVALID_ARGUMENT` → `SKILLS_ARGUMENT_INVALID` | `SKILLS_INVALID_ARGUMENT` (a reason of `STOPPED_MIDWAY`, which is gone) |
| `INVENTORY_INCOMPLETE` | `INVENTORY_FAILED`, `INVENTORY_INVALID` | | | |
| `INVENTORY_INVALID` | `DUPLICATE_SCENARIOS`, `VIOLATIONS` | | | |
| `MIGRATION_INCOMPLETE` | `INDEX`, `PINS`, `STOPPED` | | | |
| `REPORT_CHECK_FAILED` | `STALE` | | | |
| `SKILLS_CHECK_FAILED` | `DRIFT` | | | |
| `SUBJECT_CONFLICT` | `APPROVED_BRIEF`, `FLOW_TAGGED`, `TRANSITION` | | | |
| `SUBJECT_INVALID` | `FALSE_SUCCESS`, `MALFORMED_EVIDENCE`, `OPEN_BLOCKER` | `FALSE_SUCCESS`, `MALFORMED_EVIDENCE`, `OPEN_BLOCKER` | | |

The reasons of the brief's table that `canon-0-36-code-reasons` settled differently, and why: `SUBJECT_CONFLICT` keeps `APPROVED_BRIEF` and `FLOW_TAGGED` (the brief's starting table named them `UNADOPT_APPROVED_BRIEF` and `UNADOPT_FLOW_TAGGED`: the code's only other reason is `TRANSITION`, and the name of the command is not part of a situation) and has no reason for an adoption refusal, because `subject adopt` has none; `BRIEF_INVALID` has `UNREADABLE` for the read of a brief.md that is no file or no UTF-8 text, the one situation of the code that said nothing; `CONFIG_INVALID` has `CANON_YAML` (canon.yaml itself, the part no other reason names), so a wrong `specs:` section, a wrong policy and a wrong canon.yaml are three reasons; `REPORT_CHECK_FAILED` keeps `STALE` for a report that is missing or out of date, because the next action is the same; `SUBJECT_INVALID` has `FALSE_SUCCESS`, `MALFORMED_EVIDENCE` and `OPEN_BLOCKER` and no more. The gate's 11 violation kinds are not 11 reasons: three (`uncovered-cell`, `unreviewed-promotion`, `unevidenced-flip`) are `SUBJECT_APPROVAL_REQUIRED`, `stale-evidence` is `EVIDENCE_STALE`, `old-layout` is `LAYOUT_MIGRATION_REQUIRED`, and of the six that are `SUBJECT_INVALID` only the three `subject move` raises (`false-success`, `malformed-evidence`, `open-blocker`) are reasons, because each asks for a different fix (fix the behavior and record a newer audit; fix or remove the unreadable record; close the blocker finding); `trust-below-required`, `flagged` and `fabricated-evidence` are reported by `gate check` as data and are raised by no transition. Each entry of `error.details` of a refused transition carries its own code and, for those three, its reason; a debug build checks every entry, not only the first.

**An error that began no work and was an `EIO`-style read failure is the subject's `_UNAVAILABLE`** (`canon-0-36-code-reasons`, scenarios `atip.reasons.10-14`; the contract author's 1.3 rule: a command that failed before it did any work is a refusal, exit 2). These calls answered a code of exit 1, or the wrong code, for a read the system failed in a way a repeat can pass:

| Call | 0.35 answered | now |
|---|---|---|
| `canon query` (every kind, with or without `--plugin`) | `QUERY_FAILED` (exit 1) | `REPO_UNAVAILABLE` (exit 2, retryable); `QUERY_FAILED` stays for any other failure |
| `canon migrate` (the canon.yaml, the plan and the preview of the ledger) | `CONFIG_REQUIRED` (canon.yaml unreadable), `MIGRATION_INVALID` (a file of the plan) | `CONFIG_DENIED`, `CONFIG_UNAVAILABLE` or `CONFIG_INVALID` by the cause of the canon.yaml read; `MIGRATION_DENIED`, `MIGRATION_UNAVAILABLE` or `MIGRATION_INVALID` by the cause of the plan's file; `CONFIG_REQUIRED` only when canon.yaml is not there |
| `canon dispatch begin --task`, `canon evidence add --task`, `canon evidence approval-payload --task`, `canon task done` and `canon ingest plans`, on a canon.yaml they cannot read | `PLAN_SOURCES_REQUIRED` (the `plans:` section was read as absent, for an `EIO`, a refused read, a directory or text that is not UTF-8); `TASK_NOT_FOUND` (`task done`, every failure); `INGEST_FAILED` (`ingest plans`, exit 1) | one refusal for all five, by the cause: `PLAN_CORPUS_UNAVAILABLE` (the system failed the read in a way a repeat can pass; exit 2, retryable), `CONFIG_DENIED` (the system refused it), `CONFIG_INVALID` with reason `CANON_YAML` (a directory, or text that is not UTF-8); only a canon.yaml that is not there is still "no plan sources" (`PLAN_SOURCES_REQUIRED`), and `TASK_NOT_FOUND` stays for a task the corpus does not hold |
| `canon purge` and `canon export`, with a Postgres DSN that is set and cannot be reached | `RETENTION_TIERS_REQUIRED` (the same as an unset DSN) | `RETENTION_TIERS_UNAVAILABLE` (exit 2, retryable); `RETENTION_TIERS_REQUIRED` stays for an unset DSN, a credential or a `tiers.<rung>` that is not there |
| `canon purge` and `canon export`, with a Postgres DSN that is set and empty or malformed | `RETENTION_TIERS_UNAVAILABLE` (retryable: waiting never fixes a value the caller wrote) | `RETENTION_TIERS_INVALID` (exit 2, not retryable); the connect is tried only for a well-formed DSN |
| `canon query` (a tier read) and `canon tier age`, with a Postgres DSN that is set and cannot be reached | `QUERY_FAILED` and `TIER_FAILED` (exit 1), the message saying "not attached (no live DSN)" for a DSN that is set | `REPO_UNAVAILABLE` and the new `TIER_UNAVAILABLE` (exit 2, retryable), the message saying the tier "did not answer"; an unset DSN keeps "is not attached"; a DSN that is empty or malformed is `CONFIG_INVALID` (reason `TIERS`, exit 2, not retryable) for both |

New code: `TIER_UNAVAILABLE` (exit 2, retryable; `canon tier age` could not read a tier before it moved any record). The registry holds one code more than before this change and no code fewer.

`CONFIG_INVALID` of every call now carries a reason (the parse of canon.yaml and a canon.yaml that is no file were without one); `canon init --dry-run` with a wrong `skills:` section keeps `SKILLS`. `read_cause::of_io` reads the kind of an I/O error before its raw number, because `5` is `EIO` on a unix system and `ERROR_ACCESS_DENIED` on Windows (an error of kind `PermissionDenied` with raw `5` is `*_DENIED` there); the raw `EIO` is read only on unix.

**`canon schema` lists every code a command can emit** (`canon-0-36-code-reasons`, scenario `atip.reasons.13`). `canon schema evidence approval-payload` and `canon schema evidence add` did not list `TASK_NOT_FOUND`, `PLAN_SOURCES_REQUIRED` and the three `PLAN_CORPUS_*` codes, because the scan that derives the lists did not follow `error.to_cli_error()` of the plan-corpus admission of `--task`; the table of calls it cannot follow (`CALL_SITES` in `tests/schema_codes.rs`) names them for both commands, and a test calls each command with the failures and checks that the code it answered is in `canon schema <command>`. `task done` and `ingest plans` list `PLAN_CORPUS_UNAVAILABLE`, `CONFIG_DENIED` and `CONFIG_INVALID` for the canon.yaml read they now answer.

**canon declares atip/1 1.4 and writes `canon schema` in its form** (`canon-0-36-claim-1-4`, scenarios `atip.claim14.01-16`; atip/1 spec 4.4.1, 5.1, 9, 15.7, 15.8 and `approaches/migration.md` §9, issues #134 and #135). Every envelope says `meta.contractVersion` `1.4`, a `schema` answer says `meta.schemaVersion` `1.4`, and the tree still claims level `L2`. The reason is the reader: an agent reads the tree once and a command document each time it calls, and the 1.2 document carried the JSON Schema of every report, the declared `--input` schema, the rejected calls of every validator and every option and code every command has, so `canon schema finding close` was over 16 KB. A 1.4 command document is the call surface only, and what it left out is one call away: `canon schema <COMMAND> --schemas --json`.

| | 0.35 (declares 1.2) | 0.36 (declares 1.4) |
|---|---|---|
| the declaration: `meta.contractVersion` of every envelope, `meta.schemaVersion` of a `schema` answer | `1.2` | `1.4` |
| `canon schema --json` (the tree) | `commands[]` entries with `command`, `path`, `kind` (`group` or `command`), `summary`, `effect` | entries with `command`, `summary`, `effect` (a command) or `kind: "group"`; no `path`, no `kind: "command"`; a new `options`: the 37 options two or more commands define identically, defined once, which a command names |
| `canon schema <GROUP> --json` | the group with `path` and its children's entries | the same without `path` |
| `canon schema <COMMAND> --json` | every member of every option, `path`, `schemas` (the JSON Schema of each report, the `--input` fragment and the arguments schema), `input.schemaRef`, `input.option`, `validators[].rejects`, `--json`, `--input` and `--fields` and the codes `USAGE`, `INTERNAL`, `INPUT_*`, `BATCH_INCOMPLETE`, `PLAN_STALE`, `CURSOR_INVALID` and the argument-rule codes in `errors` | the call surface only: `summary`, `effect`, `idempotency`, `effectNote`, `operands`, `options`, `constraints`, `validators`, `errors`, `outputs`, `input`, `examples`; a member at its default is absent; none of the implied options and codes is listed; `commit` and `plan-digest` are listed by name on the five destructive commands |
| `canon schema <COMMAND> --schemas --json` | `USAGE`: no such option | `kind: "schemas"`: the schemas the refs of the document reach (still `#/schemas/<Name>`), `Input` (the derived schema of one `--input` document) and `rejects` (one list per validator); with no command path, with a group or beside `--errors`, `--error`, `--warnings` or `--warning` it is `USAGE`, `field` `--schemas` |
| `canon <command> --help --json`, `--version --json` | refused since this release (`canon-0-36-help-json`) | unchanged; a 1.4 tool must refuse them |
| JSON documents | compact | compact, and now proved for every command by a test of the whole tree (`atip.claim14.09`) |

What a 1.4 command document leaves out, and where it is: `--json` is always accepted; `--input` is accepted when the document has `input`; `--fields` when an output declares `fields`; the codes `USAGE`, `INTERNAL`, `INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE` (with `input`), `BATCH_INCOMPLETE` (with a batch), `PLAN_STALE` (with `--commit`), `CURSOR_INVALID` (with `--cursor`) and canon's finer replacements of `USAGE` (the exit-2 `*_INVALID` and `*_REQUIRED` codes its argument rules answer with, which a constraint, a validator or a domain of the document names). A `_CONFLICT` code of a rule stays listed. `--commit` and `--plan-digest` are listed on `purge`, `artifacts move`, `migrate`, `ledger compact` and `tier age` and on no other command, so the document alone says that a bare run of those five previews and that a command without `commit` acts when it is run. Their help is the contract's standard text (a name stands for it) in `--help`, in the document and in the guides alike: `--commit` is `Make the change; without it the command only previews.`, `--plan-digest` is `The digest of the preview this commit carries out.`, and the placeholder of `--plan-digest` is `<PLAN_DIGEST>` (it was `<DIGEST>`: the name of the contract's reserved option is its own placeholder, so a script that matched `--plan-digest <DIGEST>` in the help text or a hint reads `--plan-digest <PLAN_DIGEST>` now; the option, its value and every answer are unchanged).

Sizes, bytes of the whole stdout of the answer, newline excluded: the 0.35 column is measured on the binary of the `v0.35.0` tag, the 0.36 column on this build. The sums are the tree once and one command document, which is what an agent reads to call a command it knows by name.

| answer | 0.35 bytes | 0.36 bytes |
|---|---|---|
| `schema finding close` | 16,212 | 3,739 |
| `schema finding list` | 3,998 | 1,201 |
| `schema purge` | 7,656 | 2,207 |
| `schema skills show` | 2,384 | 1,466 |
| `schema evidence add` | 34,314 | 10,797 |
| `schema (tree)` | 22,209 | 26,852 |
| `schema (tree) + finding close` | 38,421 | 30,591 |
| `schema (tree) + finding list` | 26,207 | 28,053 |
| `schema (tree) + purge` | 29,865 | 29,059 |
| `schema (tree) + skills show` | 24,593 | 28,318 |
| `schema (tree) + evidence add` | 56,523 | 37,649 |

Each command document is smaller (`finding close` by 77%, `evidence add` by 69%). The tree is 4,643 bytes larger because it holds the 37 shared options (9,004 bytes) that every command used to carry. The sums for `finding close` (7,830 bytes less), `purge` (806 less) and `evidence add` (18,874 less) are smaller; the sums for `finding list` (1,846 more) and `skills show` (3,725 more) are larger, because a document that shrank by less than the 4,643 bytes the tree gained does not pay the tree back on a single call. The reason is the atip crate's sharing rule: it shares every option that two or more commands define identically, so the set is the crate's and not a choice of canon's (37 options, where the contract's own estimate for canon was five: `repo`, `as`, `actor`, `role`, `session`); an agent that calls several commands from one tree pays it once. `schema finding close --schemas --json` (8,629 bytes) is read only when `data` is validated or an `--input` document is built.

**Callers:** a caller that expected the 1.2 form and validated `canon schema` against the 1.2 or 1.3 schemas of the contract refuses a 1.4 tree, group or command document (the contract allows this, spec 15.8). A caller that reads without validating reads a member that is absent as its earlier default (`valueType` `string`, `required` false, `flagOnly` false, `kind` of an output `report`, no `path`) or as a feature not offered, so it uses less of canon, never more. Move such a caller as the contract's `approaches/migration.md` §9 says: read the tree once and keep its `options`; for a command, read its document and apply the defaults to what is absent; the option set is the options the document implies, the names it lists (a tree option, else a reserved option) and its own options; its errors are `errors` and the implied codes; take the JSON Schema of an output, the `--input` schema and the `rejects` of a validator from `canon schema <COMMAND> --schemas --json` (`schemas.<Name>`, `schemas.Input`, `rejects`). A caller that read `path`, `input.schemaRef`, `input.option` or `schemas` from a command document, or `kind: "command"` from a tree entry, reads them there now. `docs/cli/canon.cli.json` holds the same documents (`tree`, `commands`) and, for each command, the `--schemas` answer under `schemas`; its `specVersion` is `3`.

**The proof.** CI runs `atip check --level L2 --contract 1.4 --deep` (the job `atip`, `just atip-deep`; `just atip` runs the interface checks, without `--deep`) with the checker at `atip-check-v0.1.4` and the crate at `atip-crate-v0.1.3`; the fixture's `contractVersion` is `1.4`. The rows of 1.4 pass: `L0.compact`, `L1.code-names`, `L1.schemas`, `L1.help-json`, `L1.registry`, `L1.warnings` and the L2 rows of input, batch, safety and guide: `just atip-deep` on the debug build reports `L2 met: 74 MUST passed, 0 MUST failed, 0 MUST unprovided, 7 not applicable, 1 SHOULD advisories` in 3 min 3 s (its report is bound to `atip.claim14.14`); the one advisory is the checker's `L1.one-meaning-values` (`--kind` has no value in common between `gate promote` and `purge`), a SHOULD. `L2.input-refusals` sends `[]` for each repeatable option and canon refuses it (`INPUT_INVALID`, the key's pointer), as `canon-0-36-input-1-3` decided. The scenarios that said the 1.2 declaration or the old form are reworded (`atip.claiml2.01`, `02`, `07`, `09`, `atip.contract11.01`, `05`, `atip.check.43`, `atip.schemadoc.01`, `07`, `09`, `13`; the table is `.canon/changes/canon-0-36-claim-1-4/scenario-diff.md`) and their reviews are stale.

### Contributors

**The tests of the code renaming read one table** (`canon-0-36-codes-table`). `crates/canon-cli/tests/atip_codestable.rs` reads the replacement table above (`old_codes::replacement_table`) against `tests/fixtures/codes-0.35.tsv`, the 0.35 registry kept as data (name, exit, retryable of each of its 179 codes: the old names are in no registry view, so the data is the one place that has them) and against the registry of 0.36. The lists of codes still to rename or reclassify (`NOT_YET_RENAMED`, `NOT_YET_RECLASSIFIED` in `tests/codes_names.rs`) and the per-stage lists of old names in `old_names.rs` and `atip_l0.rs` are gone: the old-names guard derives the names no consumer may spell from the fixture and the registry (a name the error registry or the warning registry still holds is not searched for). The guard reads the skills, the website in both languages, the dashboard, the launcher, the eval scripts, the conformance cases, the design documents, the generated command documents, the scenarios outside `area=atip`, the README, ARCHITECTURE and the sources of every crate. The table of the scenarios whose sentence changed in 0.36 is `.canon/changes/canon-0-36-codes-table/scenario-diff.md`: 117 rows, each `name only` or `meaning`, for the reviewers who review them again.

**The `atip` crate and the checker (`atip check`) are the atip repository's** (`canon-0-36-atip-dep`, https://github.com/journeyWorker/atip, issue #134). The move changed nothing canon prints (when it landed, the stdout and the exit status of every command, every `canon schema` answer, `docs/cli/canon.cli.json` and the conformance corpus were byte for byte the 0.35.0 ones); what the release changes in what canon prints is the 1.4 entry above.

- The workspace no longer holds `crates/atip`, `crates/atip-check` (with its fake tool and its own fixture) and `crates/atip-probe`. `canon-cli` takes `atip` as a git dependency at the tag `atip-crate-v0.1.3` (the feature `validate` stays on, as it was), and `Cargo.lock` pins the commit the tag points at (`5079b1b`): `cargo build --locked` and, in the offline test job, `cargo fetch --locked` before the network ban work as before. The crate is newer than the copy canon had: it knows 1.3 and 1.4 (`CONTRACT_VERSION` is `1.4`), a command document has `is_async`, and its codes follow the minor. The tag was `atip-crate-v0.1.0` when `canon-0-36-atip-dep` landed and is `atip-crate-v0.1.3` with the 1.4 declaration (`canon-0-36-claim-1-4`: 0.1.1 to 0.1.3 write a reserved option by its bare name or in full by its help, and add the help text of `--dry-run`); canon declares 1.4 (`json_out::DECLARED_MINOR`).
- CI installs the checker from the atip repository (`cargo install --git https://github.com/journeyWorker/atip --tag atip-check-v0.1.4 atip-check --locked`, cached by its tag and the toolchain) and runs `atip check --level L2 --contract 1.4 --deep` once on the canon binary: the job `atip` replaces `atip-l0`, `atip-l2` and `atip-check-tests` (the L2 report holds every L0 and L1 row, so one job judges them all; `--deep` is the run that judges the declarations against the behaviour, where the default run is the interface checks only). `just atip-install` installs the same checker and `just atip` runs the same command; `just ci` runs `atip` and no longer `test-atip`.
- Gone with the crates: `just test-atip`, the nextest profile `atip` and the default profile's filter that left `atip-check` out, and the `--exclude atip-check` of `just test`, of the job `offline` and of `scripts/check-witness.sh`. `just test` is `cargo test --workspace --locked`: the tests of the crate and of the checker run in the atip repository.
- The tests of canon that tested the checker rather than canon are gone, and so are their scenarios: the 204 `atip-check` scenarios that spoke of the checker alone, the 43 scenarios of the crate features (`atip.crate12`, `atip.cratecursor`, `atip.crateplan`, `atip.crateshell`) and the two that spoke of the vendored schema copies (`atip.contract11.02`, `atip.l0.07`). `atip_check.rs` and `atip_claiml2.rs` no longer run the checker in process: the runs on canon (`atip_check_41`, `atip_check_42`, `atip_check_75`, `atip_check_98`, `atip_checkl1_31`, `atip_checkl1_34`, `atip_claiml2_03`, `_04`, `_05`, `_08`, `_10`) are the CI job `atip`. What stays is canon's own conformance: the fixture `canon.fixture.json` against `canon schema` (`atip_check_39`, `_40`), the test of the job and the recipe (`atip_check_43`, `atip_claiml2_07`) and every other test of canon. The subject `atip-check` keeps the three scenarios that are canon's (`atip.check.39`, `.40`, `.43`).

## 0.35.0 (2026-11-04)

canon adopts atip/1 1.2 and meets its L2: the batch, plan, cursor and check-order rules of the contract, `atip check` runs the L2 checks, and the `atip` crate gains `cursor`, `plan`, `given`, `jcs` and `validate`.

### Breaking

**canon declares atip/1 1.2 and claims level L2** (`canon-0-35-claim-l2`, scenarios `atip.claiml2.01-18`). This is the one entry to read for the release: the other entries below are the changes that make the claim true, and the upgrade notes of each stand with it.

| | 0.34 | 0.35 |
|---|---|---|
| `meta.contractVersion` of every envelope, a failure and the `schema` answers included | `"1.1"` | `"1.2"` |
| `meta.schemaVersion` of the `schema` answers | `"1.1"` | `"1.2"` |
| `data.level` of the `schema` tree | `L1` | `L2` |
| `INPUT_TOO_LARGE` (a source over 8 MiB, a batch over 10000 elements) | no `field` | `field` `--input`, as every failure of reading the `--input` value |
| `effectNote` of `export` | `writes the --output file (mode 0600) and one audit line` | `writes the --output file (mode 0600), replacing it if it exists, and appends one line to .canon/audit/access.jsonl on each run that succeeds; a refused run writes neither` (the path is what the fixture's `allowedEffects` lists, and the checker's `L2.idempotency` leaves out only a path the note names) |
| `data` of a batch whose elements are all `unchanged` (`canon finding close --input '[…]'` repeating closed findings) | `{"items": […], "unchanged": true}`: the contract's batch report is closed, so this broke `batch-report.schema.json` | `{"items": […]}`; each element's `status` is `unchanged`. **Upgrade note:** read `data.items[].status`, not `data.unchanged`, to learn that a batch changed nothing |
| `canon artifacts move --tier local` on a store that is already local, without `--commit` | no `meta.next` | `meta.next[0]` is the commit call with the plan digest, as for every destructive preview (spec 12.5) |

A caller that matched `"contractVersion":"1.1"` reads `"1.2"`; the members it knows are unchanged. The skills, the website pages (`cli`, in both languages) and the eval script that name the declaration say `1.2` and `L2`, and `atip.claiml2.02` fails when one spells canon's declaration `1.1` again. The checker (`atip check`) declares `1.2` too, by a constant of its own.

**CI proves the claim.** `just atip` builds the two binaries and runs `atip check --level L0 --contract 1.2` and `atip check --level L2 --contract 1.2` on canon with `crates/canon-cli/tests/atip/canon.fixture.json`, then `atip check --level L0 --contract 1.2` on the checker with its own fixture. The workflow has the jobs `atip-l0` (canon and the checker at L0) and `atip-l2` (canon at L2); `just ci` runs the recipe. The 0.34 job `atip-l1` is gone: the L2 report holds every L0 and L1 row, so a second job would judge the same rows again. A change that makes canon print something the contract forbids turns the job red on the row that fails: `--json` names it in `findings[]`. A claim of `L2` that the job does not pass cannot go out.

The fixture lists what the L2 rows run: `export` and `finding close` (writes), the `batchFailsAt` and `batchFailsFirst` of both, the `preview` of the five destructive commands (`purge`, `artifacts move`, `migrate`, `ledger compact`, `tier age`) and the `allowedEffects` (`.canon/audit/access.jsonl`) of `export` and `query`, besides `prepare`, `notRun` (`dashboard`) and the generated registry. `finding close` is listed as the replay of a close the `setup` already made, so that its answer is the same in every run. A write the fixture does not list is not run; the report names it, and the rules of its arguments are held by `arg_rules.rs` (the `constraints_hold` of the contract's table). `L2.stream`, `L2.async`, `L2.operation-key` and `L2.search` are `unsupported`: canon has no stream, no asynchronous command and no `schema --search`; `L2.input-env` is `unsupported` too, since the only option of a write that declares `env` and has a value the checker can refuse is `role`, whose variable `CANON_ROLE` is also the `env` of `--as`.

**Evidence of contract 17.2** (the 18 obligations a green checker run does not prove; `approaches/checker.md` §8, the same list in atip/1 1.2.1 and 1.3.1). A row names the tests of canon that prove the obligation, or says `N/A:` why it does not apply, or says `Gap:` what no test of canon covers. `atip_claiml2.rs` (`atip.claiml2.11`, `.12`) reads this table: every obligation has a row, every row has a test, an `N/A:` or a `Gap:`, and every test named is a `#[test]` that is not `#[ignore]`d, so it is in the workspace run.

| Obligation | Tests, or why none |
|---|---|
| tree complete | `canon-cli/tests/cli_spec.rs::every_node_of_the_clap_tree_is_in_the_spec_and_the_reverse`; `canon-cli/tests/cli_spec.rs::the_checked_in_spec_is_the_generated_one` |
| exit codes registered | `canon-cli/tests/grammar_t5_errors.rs::every_code_a_source_builds_is_registered`; `canon-cli/tests/grammar_t5_errors.rs::a_leaf_lists_only_registered_codes_and_the_exits_of_the_table`; `canon-cli/tests/schema_codes.rs::the_schema_error_codes_are_the_codes_the_sources_emit` |
| write constraints | `canon-cli/tests/arg_rules.rs::atip_constraints_03_every_declared_rule_is_refused_when_broken_and_not_when_met`; `canon-cli/tests/arg_rules.rs::atip_constraints_05_every_declared_domain_agrees_with_the_parser_just_inside_and_outside`; `canon-cli/tests/arg_rules.rs::atip_constraints_07_every_validator_refuses_every_call_it_rejects` |
| preview equals commit | `purge`: `canon-cli/tests/atip_planjcs.rs::atip_planjcs_01_the_preview_digest_is_prefixed_and_stable_and_its_next_call_commits`, `canon-cli/tests/atip_planjcs.rs::atip_planjcs_09_the_purge_preview_lists_the_audit_line_the_commit_writes`, `canon-cli/tests/atip_planjcs.rs::atip_planjcs_10_a_purge_preview_and_a_refused_commit_leave_the_tree_as_it_was`, `canon-cli/tests/paging.rs::purge_preview_then_commit_deletes_and_a_stale_digest_deletes_nothing`; `migrate`: `canon-cli/tests/migrate.rs::migrate_previews_by_default_and_commits_only_the_previewed_plan`; `ledger compact`: `canon-cli/tests/ledger_archive.rs::compaction_commits_only_the_previewed_plan_and_the_old_flag_is_gone`; `tier age`: `canon-cli/tests/tier_age.rs::a_stale_digest_moves_nothing_and_a_fresh_preview_commits`; `artifacts move`: `canon-cli/tests/spec030_storage_gate.rs::evidence_add_118_artifacts_move_previews_its_plan_then_moves_the_blobs_when_the_plan_digest_is_given`, `canon-cli/tests/atip_claiml2.rs::atip_claiml2_16_the_preview_of_a_move_to_the_local_store_leads_with_the_commit_call`. Gap: these run on the git and sqlite tiers and the local stand-in of the object store; no test commits a plan against a backend that fails part-way |
| remote effects of reads and refusals | `canon-cli/tests/query_tier_degradation.rs::git_routed_kind_query_succeeds_when_pg_and_r2_are_both_unreachable` (a read of a kind routed to git makes no remote call: it succeeds with both remote tiers unreachable). Gap: `canon.yaml` may route `session`, `run`, `event` and `handoff` to Postgres and the cold rung to s3, and `query`, `export`, `purge`, `tier age` and `artifacts move` reach them; no test uses a fake backend that counts calls and asserts none for a read or a refusal of a kind routed to a remote tier |
| secrets | `canon-cli/tests/atip_claiml2.rs::atip_claiml2_17_a_known_secret_of_the_environment_reaches_no_output_and_no_file` (a marker is the password of the Postgres DSN in `CANON_PG_DSN` and `DATABASE_URL` and the s3 secret key and access key; 14 commands, with and without `--json`, run against the unreachable tiers; no stdout, no stderr and no file of the repository holds the marker); the redaction of the `received` of an error is the atip crate's, and its test (`a_received_value_is_redacted_when_it_looks_like_a_secret`, in the crate's error module) runs in the atip repository, tag `atip-crate-v0.1.0`. Gap: the test never reaches a live tier, so a secret in a live backend's error text is not covered (`ledger_pg_live.rs` needs the docker tier) |
| commit atomicity | `canon-cli/tests/atip_planjcs.rs::atip_planjcs_05_a_change_to_what_the_plan_read_is_plan_stale_though_its_effects_are_the_same`; `canon-cli/tests/atip_planjcs.rs::atip_planjcs_06_a_writer_waits_for_a_commit_and_a_preview_does_not`; `canon-cli/tests/atip_planjcs.rs::atip_planjcs_07_a_wait_that_runs_out_refuses_and_a_killed_holder_releases_the_lock`; `canon-cli/tests/atip_planjcs.rs::atip_planjcs_14_the_lock_covers_the_span_between_the_check_and_the_first_effect` |
| operation keys | N/A: canon has no asynchronous command and no `--operation` |
| streams cut off | N/A: canon has no command with an output of kind `stream` |
| examples and guides parse | `canon-cli/tests/atip_skills_show.rs::atip_skillsshow_07_guide_commands_parse`; `canon-cli/tests/arg_rules.rs::atip_constraints_12_every_example_meets_the_declared_constraints_and_domains` |
| no /dev/tty prompt | `canon-cli/tests/atip_claiml2.rs::atip_claiml2_18_no_command_of_canon_reads_a_terminal_for_input_and_init_asks_nothing_on_one` (a source scan of every crate: no `/dev/tty`, no prompt library, and a read of stdin only in `--input -`, which refuses a terminal with `STDIN_TTY`; `canon init`, which asked until 0.34, runs under a pty and asks nothing); `canon-cli/tests/init.rs::authoring_init_96_on_a_terminal_init_asks_nothing_and_takes_the_detected_harnesses` |
| next syntax | `canon-cli/tests/atip_canoncursor.rs::atip_canoncursor_01_the_next_call_holds_the_explicit_arguments_and_the_cursor_and_nothing_else`; `canon-cli/tests/atip_canoncursor.rs::atip_canoncursor_14_a_call_given_by_input_is_carried_as_argv_options`; `canon-cli/tests/atip_l0.rs::atip_l0_12_next_entries_are_runnable_with_reason_and_json` |
| L0 paging | N/A: canon claims L2, where `schema` names every paging command and `L1.paging` judges each (the CI job that runs `atip check` at L2: `atip-l2` in 0.35, `atip` since 0.36); the fixture also lists `paged` for `query`, `finding list`, `divergence list` and `export` |
| domains and validators | `canon-cli/tests/atip_validate.rs::admits_answers_as_the_validator_does_for_every_domain_canon_declares`; `canon-cli/tests/arg_rules.rs::atip_constraints_05_every_declared_domain_agrees_with_the_parser_just_inside_and_outside`; `canon-cli/tests/arg_rules.rs::atip_constraints_07_every_validator_refuses_every_call_it_rejects` (runs the `rejects` calls of each validator on its own); `canon-cli/tests/atip_check_order.rs::atip_checkorder_18_a_constraint_beside_a_validators_fault_answers_and_each_alone_keeps_its_code` |
| conservative staging | `canon-cli/tests/atip_incomplete.rs::atip_midway_06_a_refusal_with_no_effect_is_exit_2_with_the_refusals_own_code`; `canon-cli/tests/atip_incomplete.rs::atip_midway_09_the_audit_covers_every_exit_1_code_and_each_code_exists_where_the_table_says`; `canon-cli/tests/grammar_t12_refusal.rs::a_refused_write_leaves_the_tree_and_git_status_unchanged`. Gap: no test injects, for each write leaf, a failure before the first backend call and one after it; `atip_midway_09` judges every exit-1 code of the registry by class instead |
| reasons registered | `canon-cli/tests/atip_l0.rs::atip_contract11_04_every_reason_canon_emits_is_registered_under_its_code_and_a_missing_one_fails`; `canon-cli/tests/atip_l0.rs::atip_contract11_04_no_source_emits_input_invalid_or_input_too_large_without_a_registered_reason`; `canon-cli/tests/atip_incomplete.rs::atip_midway_02_a_registry_that_registers_the_reserved_code_or_breaks_a_row_fails_the_check` |
| stopped midway | `canon-cli/tests/atip_incomplete.rs::atip_midway_03_init_is_incomplete_when_the_skill_install_meets_a_refusal_after_the_writes`; `canon-cli/tests/atip_incomplete.rs::atip_midway_07_the_first_next_step_of_a_stopped_command_reads_what_was_done`; `canon-cli/tests/atip_incomplete.rs::atip_midway_08_a_batch_element_that_stops_part_way_is_failed_with_its_reason_and_the_batch_is_incomplete` |
| warning codes | `canon-cli/tests/warning_codes.rs::atip_l0_13_every_warning_site_names_a_registered_code`; `canon-cli/tests/warning_codes.rs::atip_l0_13_no_warning_macro_call_lacks_a_code_literal`; `canon-cli/tests/warning_codes.rs::atip_l0_13_a_warning_code_has_the_registry_shape_of_a_warning_code` |

Four rows carry a `Gap:`: preview equals commit (no backend that fails part-way), remote effects of reads and refusals (no fake backend that counts calls), secrets (no live tier) and conservative staging (no per-leaf injection). The remote tiers are real in canon (`canon.yaml` routes to Postgres and s3), so those obligations are not `N/A`.

**`canon init` never asks** (`canon-0-35-claim-l2`, `atip.claiml2.18`, `authoring.init.96`; spec 5.5: "A tool MUST NOT prompt"). Until 0.34, `canon init` without `--providers` asked which harnesses get the canon skill when stdin and stderr were both terminals (0.17 D5; Enter kept the detected ones). It no longer asks: without `--providers` it takes the detected harnesses (`.claude`, `.codex`, `.omp`, `.pi` directories), on a terminal as it did off one; with none detected it installs nothing and names `canon skills install --providers=<list>`. The checker's `L0.no-prompt` runs canon without a terminal and could not see the prompt; `atip.claiml2.18` scans every crate for a read of stdin (only `--input -` remains, which refuses a terminal with `STDIN_TTY`) and runs `canon init` under a pty. **Upgrade note:** a person who ran `canon init` and answered the question now runs `canon init --providers claude,codex` (or `none`), or edits `skills.providers` in `canon.yaml` and runs `canon skills install`; scripts that passed `--providers` or ran without a terminal are unaffected. The README, the guides (`canon-storage`, the skill's own README), `getting-started` in both languages and `canon init --help` say so.

**The stateless checks of every command answer in the order of atip/1 1.2** (`canon-0-35-canon-check-order`; spec 11.7 step 6, 10.8.1, 10.8.3). A call that breaks two things at once is answered by the earlier one, with its code and `field`, the same for every tool that declares 1.2: a failure to parse (an unknown option or command word, a missing option value, a value that is no integer or not one of the `possibleValues`; the earliest on the command line) → a missing `required` argument (the operands in their order, then the options in their declaration order) → the domains (the same order) → the constraints (in the order `canon schema` lists them) → the validators (in the order it lists them). The order is the same with `--input` and without it. Codes, exits, the `constraints`, `domain` and `validators` of every document in `canon schema` and what a command does with a call that breaks one thing are unchanged; only the answer to a call that breaks several differs.

| Call (everything else valid) | 0.34 answers | 0.35 answers |
|---|---|---|
| `canon finding add … --round 0 --promote --no-promote` | `USAGE`, `--promote` (clap met the conflict first) | `FINDING_INVALID_ARGUMENT`, `--round` (a domain answers before a constraint) |
| `canon finding add --change Bad` (other required arguments missing) | `USAGE`, `--change` (clap read the value as it met it) | `USAGE`, `--round` (a missing required argument answers before a domain; the field is the first missing one) |
| `canon finding close add-login --seq x --bogus` | `USAGE`, `--bogus` (clap drops the verdict on a value when an unknown option follows it) | `USAGE`, `--seq` (the earliest failure to parse) |
| `canon finding add … --session " x" --round 0` | `USAGE`, `--session` (a value clap's parser refused) | `FINDING_INVALID_ARGUMENT`, `--round` (domains answer in the document's order: `--round` is declared before `--session`, whatever the line's order) |
| `CANON_ROLE=bogus canon finding add … --round 0` | `UNKNOWN_ROLE` | `FINDING_INVALID_ARGUMENT`, `--round` (a check on an environment value is a validator, and answers after the others; alone it is still `UNKNOWN_ROLE`) |
| `canon --as zzz nosuch` (and `canon --as zzz`, `canon finding --as zzz`) | `UNKNOWN_COMMAND` / `COMMAND_REQUIRED` (the option was moved after the command words before it was read) | `USAGE`, `--as` (a failure to parse at the place it was written) |

`--as` is a closed set the parser reads: a value that is no role is a failure to parse (`USAGE`, `--as`), as before, answered at its position on the line; `--as` still overrides an unknown `CANON_ROLE`. `CANON_ROLE` is the one variable that fills an option's value of a command; `CANON_ACTOR` fills `--actor` of `feature new` and `scenario new` (no domain) and is read by the validators of a relayed approval. A domain and a validator now judge the argument object (the value given, else the variable's, else the default); a constraint still counts only what was given (spec 10.8.1).

The refusals the stateless stage makes now say what they say in one voice, so a few messages and hints changed (the code and the `field` did not):

| Refusal | 0.34 message | 0.35 message |
|---|---|---|
| `canon evidence add` with no `--class` and no `--report` | `the following required arguments were not provided: --class, --ref` (clap) | ``one of `--class`, `--report` is required, and none was given`` |
| `canon ingest plans --dialect openspec` | `the following required arguments were not provided: --plan-source` | `` `--dialect` is given, which needs `--plan-source` `` |
| `canon init --policy light --no-policy` | `the argument '--policy' cannot be used with '--no-policy'` | `` `--check`, `--policy`, `--no-policy` are exclusive: at most one may be given `` |
| a `--change`, `--subject`, `--scenario`, `--session`, … outside its grammar | `invalid value 'Bad' for '--change <CHANGE_ID>': invalid ChangeId: …` | `--change must be a kebab-case slug: …` (the value stays in `received`) |
| an integer outside its bound (`--limit 0`) | ``invalid value '0' for '--limit <N>': `0` is below 1: an integer from 1 to 9007199254740991`` | `--limit must be an integer from 1 to 9007199254740991` |
| `canon init --policy light --no-policy` | `expected`: `light`, `standard`, `strict` | the same (the refusal of an excluding pair names the closed set of the argument at fault) |
| any domain or constraint refusal | `hint` named `canon schema <command> --json` | `hint` holds a working call, then `canon schema <command> --json` |

For contributors: no relation is declared to clap any more (`conflicts_with`, `requires`, `required_unless_present`, `ArgGroup` are gone from `cli/`): clap enforces them while it parses, ahead of the domains. They are rows of `arg_rules` (`rules_of(command, path)` lists a command's rules in document order); `arg_rules::relaxed::tree` is the tree the first parse of an invocation runs on (an argument that has a domain, and every integer, is read as text there); `validators::parse` runs that parse, the domain and constraint stage and then the real parse; `role::declare` leaves the unknown `CANON_ROLE` to `main`, which raises it after the other validators. `tests/atip_check_order.rs` builds the pairs of stages from the command documents the way `L1.check-order` does (scenarios `atip.checkorder.01` to `16`).

**`--input` follows the order of spec 11.7** (`canon-0-35-input-order`, scenarios `atip.inputorder.01-10`): read and frame, fragment validation (every problem), the command line's own parse failure, the conflict check on normalised values, then the merged arguments. Nothing changes for a document that is right and does not conflict.

| 0.34 | 0.35 |
|---|---|
| a `#` line of an NDJSON file was skipped as a comment | every non-empty line is a document; a `#` line is `INPUT_INVALID`, `reason` `NOT_JSON`, `field` `--input`. **Remove comment lines from NDJSON files** (blank lines are still skipped) |
| only the first problem of a document was reported, the keys taken in alphabetical order | every problem is reported, in the order the document wrote its keys: the first is the error (`field` its pointer, `/roundd`) and, with two or more, `error.details` holds each as `{code, reason?, message, field, expected?, received?, suggestions?, hint?}`; one problem has no `details` |
| a value outside a closed set in a document was `USAGE`, `field` `/disposition` | `INPUT_INVALID`, `reason` `INVALID_VALUE`, `field` `/disposition`, `expected` the set. The same value on argv is still `USAGE`, `field` `--disposition`: the code follows where the value came from |
| `--round abc --input '{"round":1}'` was `INPUT_CONFLICT`; `--bogus --input '{"seq":"x"}'` and `--round --input '{"seq":"x"}'` (an option with no value) were `USAGE` before the document was read | `USAGE`, `field` `--round`: the command line's own parse failure (an unknown option, a missing or ill-typed value, a value outside its set) answers before the conflict check, as it does without `--input`, **but after the document's own problems** (step 2 comes before step 3): the last two are `INPUT_INVALID`, `field` `/seq`, whatever is wrong on the command line. A missing required argument is not a parse failure: the document may give it |
| a value given on argv and in a document was compared as text, so `--round 1` and `{"round":"1"}` conflicted | compared as the number they denote: `1`, `"1"`, `-0`, `"-0"` and `0`, and `--round +1` against `1`, do not conflict; `--round 1` against `{"round":"2"}` is `INPUT_CONFLICT` with the document pointer. argv still accepts `+1` (the contract does not fix argv's spelling) |
| `{"round":"+1"}` and `{"round":1.0}` reached clap and were accepted or `USAGE` | an integer of a document is a JSON integer or a string of `-?(0|[1-9][0-9]*)` within ±(2^53-1) (`-0` is `0`); `"+1"`, `"0x1"`, `"1e3"`, `" 1"`, `1.0` and `9007199254740992` are `INPUT_INVALID`, `INVALID_VALUE` at the key |
| a number was accepted for a string option (`{"title":5}` was `"5"`) | `INPUT_INVALID`, `INVALID_VALUE`: no coercion happens (spec 11.5). Write `"5"` |
| `{"operands":[]}` and more operands than the command takes were `USAGE` | `INPUT_INVALID`, `INVALID_VALUE`, `field` `/operands` (the fragment schema: `minItems` 1, and `maxItems` when no operand is variadic) |

**Batches follow spec 11.8 and 11.11** (`canon-0-35-batch-pointers`, scenarios `atip.batchpointers.01-07`): preflight reads no state, and the three outcomes of a batch are the contract's table.

| 0.34 | 0.35 |
|---|---|
| a refusal of an element of a batch pointed at `/items/1/round` | `/1/round`: the index, then the key (`/0/operands/0`); no pointer holds `/items/`. A single `--input` is still `/round` |
| `BATCH_INCOMPLETE` had the `field` of the failed element's own error (`/items/1/operands`) | `field` is exactly `/<index>` (`/1`); the element's own pointer is in its `data.items[1].error.field` (`/1/operands`) |
| the 14 commands that have `--dry-run` (`artifacts store`, `export`, `gate install-hooks`, `gate promote`, `ingest plans`, `init`, `inventory sync`, `plugin sync`, `skills install`, `strategy promote`, `subject adopt`, `subject unadopt`) ran every element's `--dry-run` in preflight, which reads state: an element naming an object that does not exist (or a missing repository) refused the whole batch, exit 2, with the element's code, no `data`, and nothing run | preflight is steps 1 to 6 of spec 11.7 and reads no state, so those elements run: the element fails when it runs, exit 1, `BATCH_INCOMPLETE`, `field` `/<index>`, the elements before it done, it `failed` with its own `error`, the rest `skipped`. **Upgrade note: a batch of one of these commands that preflight used to refuse whole can now stop part-way, with the earlier elements written. A batch is not a transaction: read `data.items` to see how far it went, fix the failed element and run it again (the written ones report `unchanged`).** A fault that reads no state (a type, an enumeration, an unknown key, a domain, a constraint, a validator) still refuses the whole batch in preflight, exit 2 |
| an element that fails a state precondition at index 0 of one of those commands was exit 2 | exit 1, `BATCH_INCOMPLETE`, `field` `/0`, for every command, whether or not it has `--dry-run` |
| a `failed` element could carry the `data` its run printed with its failure | a `failed` element has `error` and no `data`; a `skipped` one has neither |

**`canon skills show` is the contract's guide command** (`canon-0-35-skills-show`; atip/1 1.2 spec 14, 4.8). `NAME` is optional: without it the command prints the default guide, `canon`, whose text names every guide. `--json` answers `data` in the shape of the contract's `guide.schema.json`, which `crates/atip` now vendors (`atip::GUIDE_SCHEMA`, `atip::guide_problems`; digest-pinned): `{name, text, guides, full, x-canon: {version}}`. An unknown name, or one outside the grammar of a name (an upper-case letter, a space), is the same `USAGE` refusal as before with `field` `NAME` and `expected` the guide names. The first line of every `--help` now names both entrances. The output's `meta.schemaVersion` is `2.0` (a member was removed).

| Before (0.34) | Now (0.35) |
|---|---|
| `canon skills show` (no name) → `USAGE` (`NAME` was required) | prints the default guide, `canon` (`name: "canon"` in `--json`) |
| `data.markdown` | `data.text` |
| `data.version` | `data["x-canon"].version` |
| (no member) | `data.guides`: every guide name, in order; `data.full`: whether `--full` material is in `text` |
| `meta.schemaVersion` `1.0`; `canon schema skills show` `schemas.SkillsShowReport` an inline schema | `2.0`; `{"$ref": "https://atip.dev/1/guide.schema.json"}` |
| first line of `--help`: `Agents: "canon schema --json" describes every command as JSON.` | `Agents: "canon schema --json" describes every command; "canon skills show" prints the guide.` |
| `canon schema skills show`: `NAME` required | `NAME` optional, `defaultNote` ``the default guide, `canon` `` |

Every command line in a guide's fenced code blocks now parses (spec 14.5); `tests/atip_skills_show.rs` (`guide_commands_parse`) checks it for every guide by the command documents and by canon's parser, with an `--input` document read element by element, and finds a misspelled option, a dropped required argument, a value outside its domain and an unknown command. Lines with a pipe, a redirection or a `<` that is no `<UPPER_CASE>` placeholder are outside the rule (86 lines of the guides, all unchanged). The lines that were changed:

- the syntax line of every leaf in the generated **Commands** block of `role-implementer`, `role-orchestrator`, `role-planner` and `role-reviewer` (`canon finding add --change <CHANGE_ID> [--round <N>] …`) is now a `usage:` line (`usage: canon finding add …`): it shows optional, repeated and exclusive parts and was never a command to run; the runnable example under it is unchanged (`tests/doc_gen`, the legend above the block says so);
- a trailing shell comment (`canon status   # subjects by status`) is a `# …` line above the command, in `SKILL.src.md` 332-337 and in `canon-artifact-ingest` 12-14, `canon-authoring` 95-99, `canon-context` 16-18, `canon-fmt` 12, `canon-gate` 45, 46, 740, 741, `canon-inventory` 95-97, `canon-plan-import` 67-69, `canon-plugins` 52-54, 73-75, `canon-report-dashboard` 43, 70, 129, `canon-session-ingest` 21-25, 178, `canon-storage` 125-127, `canon-subject` 43, 133, 356, 358-359, 496, 497, 570, 571, 821 (50 lines);
- a sample of canon's own output in a ```` ```stderr ```` or ```` ```output ```` block that began with `canon ` now begins `stderr: canon …` / `output: canon …` (16 lines: `canon-gate` 317, 318, 556, `canon-inventory` 17, `canon-review` 471, `canon-storage` 319, 335, 353, `canon-subject` 185, 186, 262, 319, 320, 380, 437, 438);
- the stage diagram of `canon-inventory` ("Where the index sits in the loop") names each stage before its command (`review:   canon review scenario`).

For contributors: the Commands block is generated by `tests/doc_gen`; `canon skills install` is unchanged (the installed file is still the stub that points at `skills show`).

**canon registers `STOPPED_MIDWAY` and says it where a command stopped after its earlier steps wrote (`canon-0-35-canon-stopped-midway`, `atip.midway.01-12`).** `STOPPED_MIDWAY` is the contract's reserved code (spec 7.2.1, 8.3.2) for a command that works in steps and stopped after an earlier step made its effects, because a later step met what the command refuses before its work. It is exit 1 and not retryable, `reason` is the code of that refusal (never a compound name), `meta.next` leads with a command that reads what was done and the repeat comes after it, and `canon schema --errors --json` and `canon schema --error STOPPED_MIDWAY --json` list the reasons with the fix that says what to do after reading. A batch element that stops this way is `failed` with `STOPPED_MIDWAY` and its reason as its own error and the batch is `BATCH_INCOMPLETE`. The move is a subset, as the contract allows (spec 9.10 applies to each rename): one code moves in 0.35, the others stay as the audit below decides. The rule that decides: a stop is `STOPPED_MIDWAY` only for a refusal that has no code for the work of its own; an I/O failure keeps its `*_FAILED` code (`WRITE_UNAVAILABLE` before the work is `WRITE_FAILED` during it, spec 8.3), and a stop with no earlier effect is still exit 2 with the refusal's code.

| 0.34 | 0.35 | exit |
|---|---|---|
| `INIT_SKILL_INSTALL_FAILED`, the skill source or the `skills:` section refused by `canon skills install` | `STOPPED_MIDWAY`, `reason` `SKILLS_INVALID_ARGUMENT`; `meta.next` is `canon status --json`, then `canon skills install --json` | 1 |
| `INIT_SKILL_INSTALL_FAILED`, a skill directory that cannot be written | `WRITE_FAILED` (it is the I/O category's code for the work) | 1 |
| `INIT_SKILL_INSTALL_FAILED`, any other install failure | `SKILLS_FAILED` (the code `canon skills install` gives it) | 1 |
| `canon init --dry-run` with the same causes (nothing was written) | the refusal's own code, `SKILLS_INVALID_ARGUMENT` or `WRITE_UNAVAILABLE` (2), or `SKILLS_FAILED` (1) | 2 / 1 |

A script that matched `INIT_SKILL_INSTALL_FAILED` matches `STOPPED_MIDWAY` with `reason` `SKILLS_INVALID_ARGUMENT` now (and `WRITE_FAILED`, `SKILLS_FAILED` for the other two); run `meta.next[0]` before anything is repeated, because the repeat of `canon init` would find canon.yaml already there.

**The audit of the exit-1 codes (`atip.midway.09-10`).** Every exit-1 code of the 0.34 registry was judged. *Moved*: `INIT_SKILL_INSTALL_FAILED`. *Kept*, each for one of these reasons:

| Why it stays | Codes |
|---|---|
| a real I/O failure of the work, which keeps its own name (spec 8.3) | `ARTIFACTS_STORE_FAILED`, `BRIEF_WRITE_FAILED`, `CHANGE_ADOPTION_INCOMPLETE`, `CONTEXT_OBJECT_CONFLICT`, `DASHBOARD_FAILED`, `EVIDENCE_STORE_FAILED`, `HOOKS_INSTALL_FAILED`, `INGEST_FAILED`, `INVENTORY_FAILED`, `LEARN_DEMOTION_FAILED`, `LEARN_PROMOTION_FAILED`, `LEARN_ROLLBACK_FAILED`, `LEDGER_COMPACT_FAILED`, `MIGRATE_INDEX_FAILED`, `MIGRATE_PINS_FAILED`, `MIGRATE_STOPPED`, `PLUGIN_SYNC_ERRORS`, `POLICY_APPROVAL_FAILED`, `PROMOTE_FAILED`, `QUERY_FAILED`, `REPORT_FAILED`, `RETENTION_EXPORT_FAILED`, `RETENTION_PURGE_FAILED`, `SEARCH_INDEX_FAILED`, `SKILLS_FAILED`, `TIER_FAILED`, `WRITE_FAILED` |
| the command ran and its answer is negative or incomplete (a finding, a verdict, a failed check) | `ADAPTER_EXECUTION_NOT_AUTHORIZED`, `ADAPTER_RESPONSE_INVALID`, `ARTIFACTS_VERIFY_FAILED`, `BRIEF_CHANGED_SINCE_APPROVAL`, `BRIEF_HAS_BLOCKERS`, `CONFIG_CHECK_FAILED`, `CONTEXT_PACK_TAMPERED`, `DIVERGENCE_REFUSED`, `EVIDENCE_CONTRACT_MISMATCH`, `EVIDENCE_FABRICATED`, `EVIDENCE_REPORT_CONTRADICTION`, `FORMAT_VIOLATIONS`, `GATE_TASK_BLOCKED`, `GATE_TASK_EVIDENCE_INVALID`, `GATE_VIOLATIONS`, `INGEST_SOURCE_UNUSABLE`, `INVENTORY_ABORTED`, `LEARN_EVALUATION_REJECTED`, `LEARN_PROMOTION_BLOCKED`, `POLICY_APPROVAL_UNREADABLE`, `POLICY_CHANGED_SINCE_APPROVAL`, `PROMOTE_REFUSED`, `REPORT_STALE`, `SELFTEST_FAILED`, `SKILLS_DRIFT`, `SUBJECT_GATE_VIOLATION`, `UNVERIFIABLE` |
| no earlier effect stays: the refusal is the first thing that happens, or what was written was rolled back | `BRIEF_UNAPPROVED`, `CONTEXT_GIT_UNAVAILABLE`, `DASHBOARD_NOT_BUILT`, `DASHBOARD_PORT_IN_USE`, `DISPATCH_END_IN_PROGRESS`, `EVIDENCE_BATCH_REFUSED` |
| a bug of canon | `INTERNAL`, `SERIALIZE_FAILED` |
| the batch's own code | `BATCH_INCOMPLETE` |

The candidates the contract author named, judged one by one: `MIGRATE_STOPPED` stays (every site is a write, move, remove or re-import that failed after `migrate` began; the one re-check of a destination at apply time repeats a plan-time refusal that only a concurrent writer can make true), `CHANGE_ADOPTION_INCOMPLETE` stays (the only cause is the second record's store write failing, the I/O category), `EVIDENCE_BATCH_REFUSED` stays (the refusal rolls back every record and blob the run wrote, so no earlier effect stays), `DISPATCH_END_IN_PROGRESS` stays (the end lock is taken before any effect), `PROMOTE_FAILED` stays (the staged record was written, then the ledger write failed). The rest of the move is canon's to make in a later release (spec 9.10).

**The cursor is `atip::cursor`'s, bound by the rules of atip/1 1.2, and `limit`, `cursor`, `all` and `fields` are flag-only** (`canon-0-35-canon-cursor-1-2`, scenarios `atip.canoncursor.01-14`; spec 6.9, 6.10, 9.8, 11.6, 15.10). `query`, `finding list`, `divergence list` and `export` hand the crate the arguments of the call, and the crate writes the cursor and the next page.

Upgrade note: **a cursor 0.34 issued is refused after the upgrade** (`CURSOR_INVALID`, `reason` `FOREIGN`, `field` `--cursor`, exit 2). The format changed and no reader of the old one is kept: a caller that upgrades canon between two pages of a listing starts again from the first page (drop `--cursor`). A cursor is not a value to keep: use it for the next call and no later.

| 0.34 | 0.35 |
|---|---|
| the binding was the first 8 bytes of a hash of the argument texts; the cursor held the scope, the binding and the record's key as hex, in the clear | the binding is the SHA-256 of the RFC 8785 text of the arguments (the same in every tool that declares 1.2); the cursor is one ASCII word of the form `atip.<scope>.<binding>.<position>.<check>` with a check over it: one changed character is `FOREIGN`. **It is not encrypted and not secret**: `<position>` is the base64url text of the record's key (a time, an id and a digest), so a reader can decode it. Spec 6.9 does not ask for opacity: a caller treats the cursor as a value to hand back unchanged, never reads it, and never relies on its form (the crate may change it between releases) |
| the value `CANON_ROLE` supplied for `--as` was not bound: a cursor continued under another role | it is bound, marked as the environment: **a cursor issued under `CANON_ROLE=reviewer` is `ARGUMENTS_CHANGED` when `CANON_ROLE` is changed, dropped or given as `--as reviewer`, and so is one issued without it when it is set** (`CURSOR_INVALID`, `reason` `ARGUMENTS_CHANGED`). Keep the environment of the first call for the whole listing |
| an argument given with its default value (`--repo .`) already bound | unchanged, now the contract's rule: an explicit default is given. `--limit`, `--all`, `--cursor`, `--fields` and `--json` are the only arguments a cursor does not bind (`--json` was already one) |
| the `meta.next` entry of a page was the argv of the call as it was parsed, with `--cursor <value>` in place | the entry is written from the explicit arguments of the call, normalised: every valued option as `--name=value` (so `--cursor=<value>`, `--limit=1`, `--kind=subject`, an integer by its digits), then `--json` when the call had it. No default, no value `CANON_ROLE` supplied and no `--input` is in it: a call given as `--input` or `--input -` is carried as the options its keys stand for. **A caller that looked for the word `--cursor` followed by the cursor reads `--cursor=<value>` now**; running the entry as it is needs no change |
| `--limit` and `--all` of the same call: `USAGE` | unchanged; the next call of a `--limit` listing may replace `--limit=<n>` by `--all` and reads the rest |
| `limit`, `cursor` and `all` were `flagOnly: false` in the command documents and `canon export --input '{"limit":5}'` was accepted | they are `flagOnly: true` in every command document that has them (`query`, `finding list`, `divergence list`, `export`, `retrieve`, `search`), absent from the fragment schema, and a document key `limit`, `cursor`, `all` or `fields` is `INPUT_INVALID`, `reason` `FLAG_ONLY_KEY`, `field` the pointer of the key (`/limit`, `/1/limit` in a batch). Give them on the command line. canon's flag-only set is the crate's (`atip::flag_only_options`) and `repo` and `as`; no list of the contract's options is written in canon's source any more |

`--fields` is checked the same with and without `--json` (an unknown path is `USAGE`, `field` `--fields`, in both modes); this was true in 0.34 and is held by a scenario now (`atip.canoncursor.08`). The reasons of `CURSOR_INVALID` in `canon schema --error CURSOR_INVALID` are the crate's (`atip::CURSOR_INVALID_REASONS`); their wording changed, their names did not.

**The digest of a destructive plan is `sha256:` and the JCS of its effects and inputs, a commit holds the repository write lock, and the `purge` preview lists its audit line** (`canon-0-35-plan-jcs`, scenarios `atip.planjcs.01-15`; atip/1 1.2 spec 12.4-12.8). `purge`, `artifacts move`, `migrate`, `migrate --revert`, `ledger compact` and `tier age` plan with `atip::plan`: the plan, the digest, the gate, the `meta.next` entries of the preview and of `PLAN_STALE` and the commit call are the crate's, and `canon-cli/src/safety.rs` keeps what is canon's (the effect kinds, `Reads`, how a handler reaches the crate). The digest that `safety.rs` made (the hex SHA-256 of the effects' serde JSON, no prefix, in serde's field order, over the effects alone) is gone and so is `safety::command`: the commit call is written from the call's own arguments.

| | 0.34 | 0.35 |
|---|---|---|
| `data.planDigest` | 64 lower-case hex digits | `sha256:` and 64 lower-case hex digits: the SHA-256 of the RFC 8785 JSON of `{"effects": [...], "inputs": {...}}` |
| what it covers | the effects | the effects and `inputs`: the normalised arguments and a digest of every state and file content the plan read. A change under the plan that leaves its effects alone (a record that stays, a file edited in place) is `PLAN_STALE` |
| the commit call in `meta.next[0]` | `canon purge --kind session --before 2026-01-01T00:00:00+00:00 --commit --plan-digest <hex> --json` | the arguments the preview was given, normalised, written `--name=value`, then `--commit`, `--plan-digest=sha256:<hex>`, `--json` (a call that read `--input -` or a file is written as its options; a default and a value `CANON_ROLE` supplied are not written) |
| `PLAN_STALE` | the hint named the command line it was built from | `meta.next[0]` is the preview call (no `--commit`, no `--plan-digest`) and the hint says to run it again; a digest without `sha256:` or with one character changed is `PLAN_STALE` too |
| `purge` preview `effects` | the deletes and the skips | and, when anything is deleted, the audit line the commit appends: `{"action":"append","path":".canon/audit/access.jsonl","detail":…,"line":{"operation":"purge","kind":…,"scope":"routed_and_aging_destinations","sensitive":false,"result_counts":{"matched":N,"deleted":N}}}` last (`actor` and `at` are known only when it is written); nothing to delete, no audit effect and no line |
| the five report schemas (`purge`, `artifacts move`, `migrate`, `ledger compact`, `tier age`) | `Effect` of canon | `planDigest`, `effects` and `committed` are `atip::plan::Preview`, whose `Effect` is the crate's (`action`, `path?`, `record?`, `detail?`, and members of a tool's own: the audit effect's `line`); `schemaVersion` is `1.2` (was `1.1`) |

**Conformance corpus.** The expectations of 29 cases were re-blessed (`conformance/regenerate.sh`): `.canon/repo-write.lock` in the `.gitignore` lines `init` and `migrate` write, the new `REPO_WRITE_BUSY` row in the `canon schema` documents, and the digest of the three cases that commit a `migrate` (`sha256:` form: their `case.yaml` carries the digest of the plan the new rule makes).

**What `inputs` holds.** `inputs.arguments` is the call's explicit arguments by option name, normalised (an integer as a number, a repeated option as an array, the operands as `operands`), without `--commit`, `--plan-digest`, `--json`, `--input`, canon's `--repo` and `--as`, and `migrate`'s relay options (`--relayed-via`, `--actor`, `--approver`, `--note`: they say who relays the human's answer, not what the plan is, so a commit with them is the plan the preview made). `inputs.reads` has one `sha256:` digest for each state or file content the plan read; a directory is the digest of its entries by name and content (`dir:sha256:…`), a path that is not there is `absent`, the lock files and `.canon/migrate-backup/` are not read:

| Command | What the plan read (`inputs.reads`) |
|---|---|
| `purge` | `canon.yaml`; every record of the kind in every rung it lives in, with its content digest (`records`: the whole kind, not only the removal set, since the plan picks the set from it), and for `trajectory` the learn store's (`learn-records`) |
| `artifacts move` | `canon.yaml` and `.gitignore` (both rewritten); the blobs of the local store by content digest (`blobs`, each hashed by the plan: its name is its bytes) and the entries that are not blobs (`not-blobs`) |
| `migrate` | `canon.yaml` and every path the plan moves, rewrites, renames or removes, by content (the file, or the tree under a directory it moves: spec roots, changes, briefs, ledger files, `.gitignore`, hooks) |
| `migrate --revert` | the backup's `tree-manifest.json`, `tree-after.json` and `names-journal.json`, and the repo as it is now at every path the revert restores or removes |
| `ledger compact` | the ledger and its archive, file by file |
| `tier age` | `canon.yaml`; every record of each aging rule's kind in its source rung, with its content digest |

**The repository write lock** (spec 12.7 is a MUST: the plan cannot change between the check of its digest and the effects). A commit holds `.canon/repo-write.lock` (`canon_model::paths::REPO_WRITE_LOCK_FILE`, an OS advisory lock on `canon_store::file_lock::FileLock`: a bounded wait, released when the holder exits however it exits, the file removed only by a refused call that had to make it) from before it recomputes its plan to after its last effect; a preview holds nothing. Every other leaf that writes what a plan reads holds it while it writes. A wait that runs out is `REPO_WRITE_BUSY` (new; exit 2, `retryable`; hint: run the same command again in a moment): nothing was started. The lock is the outermost one (taken before the scenario-index lock and the artifact-store lock, never while holding either) and re-entrant in its thread (a writer's scenario-index refresh holds it too). **The audit of the writers** (`write_lock::POLICY` has one row, with its reason, for every leaf of `canon schema` whose effect is not `read`, and a test fails for a leaf that has none):

- *Hold the lock for the whole run* (unless the run writes nothing: `--dry-run`, `init --check`): `artifacts store`, `brief approve`, `change new`, `context-pack add`, `dispatch begin`, `dispatch end`, `divergence accept`, `divergence add`, `divergence defer`, `divergence resolve`, `evidence add`, `evidence audit`, `feature new`, `finding add`, `finding close`, `gate install-hooks`, `gate promote`, `task done`, `ingest plans`, `ingest records`, `ingest sessions`, `init`, `inventory sync`, `plugin sync`, `policy approve`, `prompt add`, `review change`, `review scenario`, `scenario new`, `skills install`, `strategy promote`, `strategy rollback`, `subject adopt`, `subject new`, `subject unadopt`, and `subject move` with `--to` (without it the leaf reads). They append to the ledger, store blobs in the artifact store, write briefs, specs, hooks, skill files and `canon.yaml`: what `purge`, `tier age`, `ledger compact`, `artifacts move` and `migrate` read, move, rename and rewrite.
- *Hold it for the whole run unless it polls*: `ingest records` and `ingest sessions`; with `--watch` they hold it for each pass and release it before they sleep, so one watcher never blocks the other writers.
- *Hold it for a commit* (a bare run is a preview): `purge`, `artifacts move`, `migrate` (`--revert` too), `ledger compact`, `tier age`.
- *Hold it for the one write*: the scenario-index refresh a reader owes (`subject show`, and the writers above) and the dashboard's `POST /api/briefs/approve` (a server cannot hold it for its run; the page gets `503` when it is busy).
- *Do not hold it*: `dashboard` (above), `demo init` and `demo review` (a throwaway demo repository no plan reads), `export` (the `--output` file and one line of the append-only access audit, which no plan reads), `report build` and `report snapshot` (scratch files under the system temp dir and the derived, gitignored snapshot). The reads (`query` appends one audit line too) hold nothing.

**The lock file** is made by the first call that locks it (`write_lock::hold_within`: opened with create, never truncated; a file the repository already had is never deleted, and one a refused call made is taken back, below), so a repository set up by 0.34, or one that never ran `canon init`, is locked from its first call and no commit runs unlocked for want of the file; nothing needs re-running. The call that makes it keeps it out of `git status` with a line in `.git/info/exclude` unless `.gitignore` names it already (`canon init` and `canon migrate` write that line), so no tracked file is edited; a directory with no `canon.yaml` has no plan to protect and nothing locks there. A refusal leaves no trace (spec 8.2, 11.2): a call that had to make the file to take the lock (and the `.canon` directory, and the line in `.git/info/exclude`: an existing exclude file is cut back to its length, one the call created is removed) takes all of it back, while it still holds the lock, when it ends with a non-zero exit (a stale digest, a refusal inside the leaf, a store that cannot be written), so the tree of a repository with no lock file is byte for byte what it was after `purge --commit` answers `PLAN_STALE`; a file that was there is never removed and a call that succeeds keeps what it made. A waiter that got the lock of the file that was unlinked locks the file that is there instead (`FileLock::acquire` checks that the path still names what it locked), so the lock still excludes. The tests that compare trees no longer leave the lock file out. A commit that waits on the lock past its time is `REPO_WRITE_BUSY`. `canon migrate --revert` restores the `.gitignore` the repository had, so a repository whose `.gitignore` had no line for the lock file shows it as untracked after a revert only when `.git/info/exclude` does not name it.

**Upgrade note.** A preview made by 0.34 is `PLAN_STALE` in 0.35: its digest has no `sha256:` and covers no inputs, and no compatibility path reads it. Run the preview again and commit the digest it prints (`meta.next[0]` is the call). A caller that previews and commits in one script is not affected; only one that upgraded canon between the two is. No code of canon stores a digest in a record or a backup (0.34 audit), so no stored digest became invalid. A script that parsed `planDigest` as 64 hex digits reads `sha256:` and 64 hex digits; a script that took the commit call from `meta.next[0]` needs no change, one that built it by hand writes `--plan-digest=<digest>` (the space form still parses). `.canon/repo-write.lock` is made by the first call that locks it. A writer that waited 30 seconds for a commit answers `REPO_WRITE_BUSY`: run it again.

### Added

- **`error.details`** (spec 7.1.1): `atip::CliError::details(errors)` lists every error of one input and `ErrorBody.details` carries them, as `ErrorDetailBody` items (`code`, `reason?`, `message`, `field?`, `expected?`, `received?`, `suggestions?`, `hint?`; no `retryable`, no nested `details`), when there are two or more; the first is also the error itself. In text mode each is a `problem: <field>: <message>` line. canon uses it for the problems of an `--input` document (`canon-0-35-input-order`).
- **`atip check --level L2` runs, and `LEVEL_UNSUPPORTED` is gone.** The level is atip/1 1.2's L2 (https://github.com/journeyWorker/atip, tag v1.2.0, `approaches/checker.md`): 30 rows after the 28 L0 and 31 L1 checks, in the order of the checker document (`canon-0-35-check-l2-input`, `-safety`, `-guides`; `atip.checkl2input.01-22`, `atip.checkl2safety.01-14`, `atip.checkl2guides.01-14`). `LEVEL_UNSUPPORTED` (exit 2, which 0.34 answered for `--level L2`) leaves `atip check`'s registry and its fixture: no level above L2 exists to refuse, so the code has nothing to say (a removal, not a rename; no other code is renamed). An unknown level is `USAGE` as before. canon declares L1 until `canon-0-35-claim-l2` lands, so `just atip` still runs L0 and L1 on canon.
  - **`--input` and batches (15 rows).** `L2.input-present`, `-example`, `-refusals`, `-tty`, `-usage`, `-reasons`, `-fragment`, `-normalise`, `-conflict`, `-env`, `-pointer`, `-dash-values` and `L2.batch-preflight`, `-incomplete`, `-ok`. Every probe is built from a passing fixture invocation split between argv and a document (a command line, the operands in a document, the integers as numeric strings, a different value, the same value written another way, an `env` value that must apply after the merge, a broken constraint, a key left out, a value that starts with `-`, `{` or `[`). A write command the fixture does not list is named under `unlisted` and never run. `L1.numbers` also gives `9007199254740992` in a document, as a number and as a string. At L2 `input.example` is `L2.input-example`'s and the flag-only shape of `--commit` and `--plan-digest` of a destructive command is `L2.destructive-safety`'s: one owner for one pass condition.
  - **Safety and effects (10 rows).** `L2.idempotency` (each `ok` write run twice in one sequence: `replay-safe`, `once`, `content-keyed`; `appends` is not tested), `L2.destructive-safety`, `-preview`, `-preview-stdin`, `-stale`, `-half`, `-commit` (a preview and its commit run in one sequence; a digest changed by one character is `PLAN_STALE`; `--commit` alone and `--plan-digest x` alone are `USAGE`, its finer replacement or the code of the `requires` rule), `L2.async` (the start, `next[0]`, and the worker driven to `done`, `failed` and `timeout`), `L2.operation-key` (the same key twice, a fresh key twice at once, the key with another payload; the state after the concurrent pair is compared with the state after one start), and `L2.effects`. **`L2.effects` runs at every level**: a MUST at L2, a SHOULD at L0 and L1 (it never changes a level), so a run has 29 checks at L0 and 60 at L1. It runs `--version`, `--help` of the tool and of every command, every `--dry-run` and every successful `read` command of the fixture with the changes to the directory and `HOME` measured; a `read` command changes only the paths its `allowedEffects` lists, and only when it has an `effectNote`. What `schema` changes is `L1.no-state`'s, not this row's. On canon this row is a SHOULD advisory at L1 until `canon-0-35-claim-l2` lists `query`'s access line (`.canon/audit/access.jsonl`) under `allowedEffects` in canon's fixture; `just atip` stays green. The glob of `allowedEffects` is `*` (no `/`), `**` (any run), `?` (one character), a leading `~/` for `HOME`.
  - **Guides, streams and search (5 rows).** `L2.skills` (`skills show`, each listed guide and `skills show nosuch-xyz`, in an empty directory with a minimal environment, each validated by `guide.schema.json`, each measured), `L2.guide-commands` (every line of a fenced code block that starts with the tool name is read by the engine of `L1.examples` after `<UPPER_CASE>` is replaced by a valid value; a line with a pipe, a redirection, `;`, `&`, `$(` or a backtick is reported and not judged; the finding names the guide and the line), `L2.help-guide` (the first line of `--help` also names `skills show`), `L2.stream` (the start line, the events against `eventRef`, one `end` line, start and end agree, the exit is the end result's, a usage error before the stream is one failure envelope without `start`) and `L2.search` (a SHOULD: the fixture's `search` questions find the expected command in the first five entries).
  - **Fixture keys of L2.** `commands.<id>.batchFailsAt` and `batchFailsFirst` (`[{input: [documents], index}]`), `preview` (argv lists), `async` (`{start, worker, outcomes}`; `worker` is the name of the environment variable the tool's test build reads to pick the outcome `done`, `failed` or `timeout`), `allowedEffects` (glob list) and the top-level `search` (`[{query, expect}]`). A malformed one is `FIXTURE_INVALID`, `WRONG_SHAPE`, exit 2. A batch row that lacks its `batchFailsAt` or `batchFailsFirst`, a destructive command without a `preview` and an async command without `async` leave the row `unprovided`, naming the key.
  - **What the L2 fixture keys mean, and the glob of `allowedEffects`** (`atip check --help` names them too). `preview` is a list of argv arrays that preview a destructive command. `async.start` is the argv that starts the work, `async.worker` the NAME of the environment variable the tool's test build reads (the checker sets its value to `done`, `failed` or `timeout`) and `async.outcomes` the outcomes that fake worker supports: an outcome it leaves out makes `L2.async` `unprovided`, naming `commands.<id>.async.outcomes`. `search` is `[{query, expect}]`. `allowedEffects` is a list of globs for the files a successful read may change: a path is relative to the working directory (`./` optional) or to `HOME` with `~/`; `*` matches within one path segment, `**` across segments, `?` one character but `/`, no classes or braces, and the whole path must match. Snapshots count files only: a directory, made to hold a changed file or left empty, is no effect (the file is judged), so `allowedEffects: [".canon/audit/access.jsonl"]` is enough. Also: `next[0]` of an async start waits when it carries the reserved option `--wait`, and a tool no command of which has that option leaves `L2.async` `unsupported`; a write command the fixture does not list never makes a row `unsupported` (it is `unprovided`, naming it); `skills show` writing a file fails `L2.skills` alone (`L2.effects` leaves it out, as it does `schema`); `L2.batch-preflight` gives the flag-only arguments of a rule on argv and builds the item from the rest, a rule on flag-only arguments alone can be broken by no item and leaves the row `unsupported` when no other probe exists; `INPUT_TOO_LARGE` is refused on `--input`; a `notRun` command refused at its start by a precondition code is `unprovided` carrying the code, as any fixture call (any other refusal, or ending on its own, is a fixture error); the exit number of `INPUT_INVALID`, `INPUT_CONFLICT` and the constraint codes is `L0.ok-exit`'s alone.
  - **Two more rulings of the ATIP author.** `L1.tree` passes when the tree declares a level at or above the claim (levels are cumulative: an L1 claim against a tree that says L2 passes); a tree below the claim fails. `L2.idempotency` leaves the paths of the command's fixture `allowedEffects` out of the before/after comparison of a repeat: a named side effect such as an audit line does not count against replay-safety.
  - **Two rulings on `--input` rows.** `L2.input-env` probes only an option that is the sole declarer of its `env` variable in the whole schema (`--as` and `--role` share `CANON_ROLE`, so neither is); with none the row is `unsupported`, decided from the tool's description. `L2.input-fragment`, `-normalise` and `-env` compare `/data` after running the reference argv form twice, each on a fresh copy of the same state: paths whose values differ between the two runs (a timestamp) are varying and left out; exit, `ok`, `error.code`, `field` and the rest of `data` are still compared, so a write that prints a timestamp can be listed as its first run.
  - **`L2.input-dash-values` and the digest form.** A candidate string argument whose probes are all refused by a registered precondition code cannot tell (the state decides, not the value): the next string argument in declaration order is tried, and the row is `unprovided` only when none gives a verdict. A refusal whose `field` is the argument and whose `received` is the injected value shows it was read as a value and counts as a pass. The destructive rows read `--plan-digest <v>` and `--plan-digest=<v>` (spec 9.12.1) alike, and the stale probe alters the digest in the form `next[0]` has it.
  - **Review of checker.md 1.3.1.** `L2.async` always checks that the start exits 0, that `next[0]` exists and that it is a read command (`start-next-exists`, `start-next-reads`); the done, failed and timeout outcomes are driven only when `next[0]` carries `--wait`, and without it a note says they were not checked (a tool whose `next[0]` only reads the status passes). `L2.idempotency` leaves an `allowedEffects` path out of the repeat comparison only when the command's `effectNote` names it, and the `notes` of the row list the excluded paths. A `notRun` command refused at its start is a fixture error when the code is not registered, its `field` names an argument, or (with its document) it is declared on a constraint or a validator. In `L2.input-dash-values` a `/operands` field names an operand candidate only, and a refusal naming the value counts as reading it as a value only when its code is not `USAGE` or an `INPUT_*` framing code. `L1.tree` notes that a tree above the checked level was not checked at that level.
  - **Snapshots count files, and `USAGE` stands for its finer replacement everywhere** (checker.md 1.3.1 sections 2 and 4). A snapshot lists files (path, size, SHA-256) and symlinks, no bare directory: a directory made to hold an allowed file, or left empty, is no effect for a read, a repeat or a refusal (the report names `./.audit/access.log`, never `./.audit`). The one `USAGE` test of the checker (`L1.schema-errors`, `L1.constraints`, `L1.paging`, `L1.fields`, `L1.examples`, `L1.next`, `L2.destructive-half`, `L2.input-pointer`, `-conflict`, `-usage`, the batch preflight and the fixture refusal of a command) is now one function of the code and the `field`: `USAGE`, or a registered exit-2 code whose `field` names an argument (`--name`, or a pointer into a document), whatever its name (`OPTION_INVALID` included). A reserved code (`PLAN_STALE`, `CURSOR_INVALID`, `UNKNOWN_COMMAND`, an `INPUT_*` code) and a code a command document declares on a constraint or a validator never replace it. `L1.registry` also accepts a registry with `OPTION_INVALID` (exit 2) and no `USAGE`. A `notRun` command with no `ok` invocation, refused at its first example with a code its document declares, is now a fixture error as one with an `ok` invocation is.
- **`atip check --json` lists every finding of a check (`data.checks[].findings[]`).** A check that is `fail` or `unprovided` has `findings`: one entry for each thing it found, never cut and never capped. An entry is `{kind, message, argv?, code?}`: `kind` is the name of the condition the check judged (`version-is-claim`, `paged-next-cursor`, `returned-at-most-limit`, ...: the public spelling of the report, one per condition, the same names the checker's tests plant; a rename is listed here with the old and the new name), `message` is the sentence `reason` is made of, `argv` is the call that decided it (the same argv `observed` shows; absent for a finding that rests on a whole document, such as the registry rows), and `code` is an error code a refused fixture call carries. A check that lacks a fixture entry has one finding of kind `missing-fixture-entry` for each, and the `message` is the entry (`commands`, `probe`, `registry`, `warnings`, `globalOptions`, `commands.<id>.paged`, `commands.<id>.domainRejects`, ...). Two kinds are not conditions: `ran-over-time-limit` (an invocation the check made for itself ran over the time limit) and `missing-fixture-entry`. `pass`, `unsupported` and `entailed` checks have no `findings`; the SHOULD checks' `advisories` stay where they were. `reason` is still the first three messages, each cut at 240 characters, and `and N more`; the text report is the text it was, and a line whose reason is cut ends with `(all in --json findings)`. A condition that failed for several things at once (`reserved-codes`, `entries-valid`, `error-answers`, `required-codes`, `commands-registered`, the `schema-doc` validation of `L1.tree` and `L1.walk`) now has one finding for each thing, so its `reason` joins them with `; ` where `reserved-codes` joined them with `, ` and a list inside one message was cut at three. Results, levels and exit codes do not change.
- The `atip` crate knows the minor 1.2: `atip::Minor` (`V1_0`, `V1_1`, `V1_2`; `parse`, `as_str`, `at_least`) and `atip::CONTRACT_VERSION`, now `"1.2"`, the newest minor the crate implements. **It is no tool's declaration.** canon declares `json_out::DECLARED_MINOR` (`"1.1"`) and `atip check` `output::DECLARED_MINOR` (`"1.1"`, `"1.2"` since `canon-0-35-check-1-2`), so `meta.contractVersion` of canon is the same bytes as in 0.34 (`canon-0-35-crate-1-2`, `atip.crate12.01-03`).
- `atip::RESERVED_CODES`: the thirteen reserved codes (spec 7.2.1) with exit, retryability and the minor that introduced them, `STOPPED_MIDWAY` (exit 1, not retryable, 1.2) last; `atip::reserved_code(name, minor)` and `atip::registration_problem(minor, code, exit, retryable)`, the check that a registry row keeps the reserved exit and retryability, which `atip check` (`L1.registry`) and a tool's own tests share. In a 1.1 or 1.0 document `STOPPED_MIDWAY` is the tool's own code, so it is not judged there (spec 8.3.2). The checker's copy of the table is gone (`atip.crate12.04-05`).
- `atip::flag_only_options(minor)`: `json`, `input`, `commit` and `plan-digest`, and since 1.2 `limit`, `cursor`, `all` and `fields`; a tool adds its own (canon's `repo` and `as`) before it passes the set to `project::option_doc`. `atip::flag_only_problems(options, minor)` names an option of the set that a command document does not mark `flagOnly` (`atip.crate12.06-07`).
- `atip::ReasonInfo::from_code`, `atip::reasons_with_exit` and `atip::with_row`, `const fn`s that build a row's `reasons` from the other rows of the table, for the `STOPPED_MIDWAY` row whose reasons are the tool's exit-2 codes (spec 8.3.2): the order of the table does not matter, and a code the table does not hold stops the evaluation (`atip::reason_of_code`), so it does not compile (`atip.crate12.08-09`).
- **`atip check` takes a claim of atip/1 1.2, and `L1` runs the 1.2 rows for it.** `--contract` and the fixture's `contractVersion` take `1.0`, `1.1` and `1.2` (`USAGE` and `FIXTURE_INVALID` list the three; two claims that differ are still `USAGE`); everything that was true of a 1.1 claim (`L0.hint-form`, `L1.hint-command`, the `contract` and `contractVersion` markers) is true of a 1.2 one, and `data.contractVersion` is the claim. The checker's own envelope and `atip.fixture.json` say `1.2` and it passes its own L0 checks as a 1.2 claim. A 1.2 claim runs **`L1.check-order`** (MUST; new, after `L1.validators`; spec 11.7 step 6): for each runnable command the checker changes one passing invocation into a pair of faults (two unknown options, an unknown option and a value of the wrong type, an unknown option and a missing required argument, a missing required argument and a broken domain or constraint, two broken domains, a broken domain and a broken constraint, two constraints with different codes, a constraint and a validator with different codes), runs the pair and the earlier fault alone, and finds that the answer of the pair must have the code and the `field` of the earlier stage (kind `earlier-stage-answers`; a pair that needs a third fault is not used; `unsupported` when no command has a pair, `unprovided` with `commands.<id>.ok` when none has an invocation to change). It adds the 1.2 half of four rows: `L1.grammar` (`limit`, `cursor`, `all` and `fields` have `flagOnly: true`; kind `reserved-shape`), `L1.registry` (`STOPPED_MIDWAY` has exit 1 and is not retryable; kind `reserved-exit`; below 1.2 the name is the tool's own code and any exit is allowed), `L1.paging` (the `next` entry of a `paged` call: `--limit 1` replaced by `--all` is not refused with `CURSOR_INVALID` (`cursor-survives-all`); an option written out at its declared default that is not `null`, and a variable of an option the call did not give set to another valid value, are (`cursor-bound-to-given-arguments`, `cursor-bound-to-environment`); a command with `input` is paged through `--input -` (`paged-through-input`) and its `next` carries no `--input`, no default and no variable it did not give, and goes on from that page (`next-after-input`); an `--all`, default or `env` the command does not have is `unsupported` for that part and is told in `notes`) and `L1.fields` (the first selection with no `--json` is not refused (`fields-without-json`), and an unknown path ends exit 2 with the error on stderr with no `--json` either (`unknown-path-refused-in-text`); the text is not compared). **A 1.1 or 1.0 claim has none of these**: the report has no `L1.check-order` and the same results as before. `exec::Call::with_stdin` gives a call a document on stdin.
- The contract examples and schema copies the checker's tests read are the tag `v1.2.0`: `schema-doc.schema.json` of `crates/atip` (only the description of `flagOnly` changed; its digest pin moves), the new examples `tally` (1.1) and `acme` (1.2) (`schema-errors-tally.json`, `schema-command-tally-entry-list.json`, `report-failure-acme-deploy-start-stopped-midway.json`, and the invalid `schema-command-acme-member-list-limit-not-flag-only.json`, `schema-errors-acme-stopped-midway-exit-2.json`, `stream-acme-build-start-contract-version-1-0.ndjson`) with `TABLE.md`. A case of `L1.output-data` that marks an optional field required in the output schema is pinned: it is caught (`data-validates`), and `L1.fields` fails with it (`atip.check.99-113`).
- **`atip check` fixture key `notRun` names the commands that do not end on their own (atip/1 1.2.1, approaches/checker.md 5).** `notRun` is an array of command ids (`"notRun": ["dashboard"]`), beside `commands`, for a command that serves until it is signalled. The checker runs each **once**: the first `ok` invocation of the fixture, else (from L1) the first example of its document, with `--json`, reading its output up to the end of its first JSON document; it confirms the process is still running, then ends it by SIGTERM (SIGKILL after two seconds). That one document goes to `L0.envelope`, `L0.no-null`, `L0.contract-version`, `L0.next` and `L1.output-data`, and the exit of a run the checker ended is not judged. **Every other run that would succeed is skipped and reported**: a further `ok`, `paged`, the other examples, a `next` entry that names it, the values `L1.domains` expects the command to accept; each check says what it skipped in `skipped` (`serve: `serve --port 8080 --json` (an example): notRun`) next to `notRun` (`(not run: serve)` on the text line). **The runs that the checker expects to be refused still run**, since a refusal ends: the pairs of `L1.check-order`, the generated refusals of `L1.constraints`, `L1.numbers` and `L1.validators`, the out-of-range values of `L1.domains` (a command that accepts one and serves on is a failure of `L1.domains`, killed at the time limit). A check whose every run was skipped is `unprovided` (kind `all-runs-not-run`): listing commands under `notRun` cannot pass a level. A command in `notRun` that is also in `commands` is allowed; its first `ok` is the one run and the rest are skipped. `FIXTURE_INVALID` (exit 2, `--fixture`, no check runs) for: the wrong shape, a repeated id, the `probe`, from L1 an id the tool's `schema --json` tree lacks, from L1 a command whose document has no `effectNote`, and a command that ends on its own within the time limit, before or after its first document. A command that prints no document within the time limit fails `L0.envelope` (kind `document-before-timeout`); one with no `ok` invocation and no example leaves those checks `unprovided` (`missing-fixture-entry` `commands.<id>.ok`). canon's own fixture lists `dashboard`, whose first document is its `url` envelope; the fixture's `prepare` gives the sandbox repo a stub `packages/dashboard` app so that canon, built without the embedded app, serves.
- `atip::cursor` (`canon-0-35-crate-cursor`): the paging cursor's binding, encoding, decoding and next-page argv, one implementation for every tool. `Cursors::new(minor)` (or `for_declared("1.2")`, which refuses a minor the crate does not know) binds an invocation's arguments by the minor the tool declares: 1.1 (and 1.0) binds every explicit argument except `--limit`, `--cursor` and `--fields`, `--all` and `--json` included, and has no environment source; 1.2 leaves out `--json`, `--limit`, `--all`, `--cursor` and `--fields`, counts an argument given with its default value as given, and binds a value an option's `env` variable supplied, marked as environment. `--input` is in neither, as its arguments are already in the list. A `false` switch, a `0` count and an empty repeated option are not given (spec 10.7.2). The binding is the SHA-256, 64 lower-case hex digits, of the RFC 8785 text of the arguments (in the minor's own document, so a cursor of 1.1 is never accepted by 1.2), so the same arguments bind the same in every tool whatever their order or spelling. `encode` writes a cursor as one ASCII string with no whitespace or quote (scope, binding, position, a 16-digit check) and `decode` returns the position or a `CursorInvalid`: `FOREIGN` for any text that is not a cursor of the crate (one changed character included) or was issued by another command, `ARGUMENTS_CHANGED` for other arguments, and `CursorInvalid::expired()` for the tool to say when it cannot resume the position. `CliError::from(CursorInvalid)` is `CURSOR_INVALID` (exit 2, not retryable) with `field` `--cursor`, the `reason` and a hint; `CURSOR_INVALID_REASONS` are the three rows a tool registers. `next_page_argv(path, given, cursor, json_mode)` writes the call that continues a page: the explicit arguments, `--cursor=<cursor>` in place of any earlier one, `--json` in JSON mode, and the operands after one `--`; a default, an environment value and `--input` are not written, so the same call in the same environment binds the same (`atip.cratecursor.01-11`). The text of a cursor is the crate's to change between releases; canon's own cursors move to it in `canon-0-35-canon-cursor-1-2`, so canon prints the same cursors as in 0.34 until then.
- `atip::given::{Given, write_argv}`: an invocation's normalised arguments (name, kind, value, source, the tool's own flag-only mark) and their argv in the forms of spec 9.12.3 and 11.9: `--name=value` for every valued option (so no value is read as an option, a stdin selector or an inline-JSON or file selector), a `true` switch as `--name`, a count's name repeated, a `json` value as its compact text in one word and the operands after one `--`. The plan digest of `canon-0-35-crate-plan` writes its argv with it too.
- `atip::jcs::to_string`: RFC 8785 canonical JSON for the values a tool digests: members sorted by UTF-16 code units, the escapes of the RFC, no whitespace, `null` and empty members kept, and numbers in the ECMAScript form RFC 8785 3.2.2 requires (the shortest digits that read back, no exponent from `1e-6` up to below `1e21`, `1e+21` and `1e-7` forms outside it, `-0` as `0`: `1`, `1.0` and `1e0` are `1`, `100.000` is `100`, `0.1`, `4.50` and `2e-3` are `0.1`, `4.5` and `0.002`), checked against RFC 8785's Appendix B (where two numbers of the shortest length are equally close, the even one, as ECMAScript chooses: `1424953923781206.25` is `1424953923781206.2`). An integer that serde reads as a 64-bit integer beyond ±(2^53-1) is `jcs::Error::NumberNotSafe` instead of a digest another implementation would compute differently: a plan or an argument holds such an integer as a string, as the contract repository's examples README says (an integer written with more digits than 64 bits hold is read as a double before the crate sees it, so a tool puts it in as a string too). `sha2` is now a dependency of `atip`, and `serde_json` is read with `float_roundtrip` (a number written with digits is the nearest double, as in every other implementation; the feature applies to the whole workspace and changes no output) (`atip.cratecursor.12`).
- **The plan digest vectors of the contract repository are run against the crate** (`canon-0-35-crate-plan`, `atip.crateplan.12`): the nine `examples/plan-digest/` documents of atip v1.2.1 (empty effects, key order at every depth and by UTF-16 code units, integral and other numbers, strings and escapes, nesting, a preview-shaped plan, large integers as strings) are vendored byte for byte under `crates/atip/tests/fixtures/plan-digest/`, pinned by the SHA-256 of each file and by the tag, and `atip::jcs` and `atip::plan::{digest_of, Plan::digest}` give every vector's canonical text and `sha256:` digest. Making them pass changed three things that were narrower than the RFC: `jcs` writes fractions and exponent forms as RFC 8785 says instead of refusing them (before, a fraction was `jcs::Error::NumberNotSafe`), `Effect.detail` is a JSON value (a string or a structure: the vectors have `{"from": 1, "to": 2}`), and `Plan` and `Effect` implement `Deserialize`. `atip::plan::digest_of(&Value)` is the digest of a plan document of a tool's own shape.
- **`atip check` L1.paging (a claim of 1.2) writes out the default of a repeatable option one occurrence for each element, and says when it cannot read a `next` entry.** A repeatable option declares an array default (`["a", "b"]`); the check gave it as one value, the JSON text of the array, which an enum or integer option refuses with `USAGE`, so a conforming tool failed `cursor-bound-to-given-arguments`. It now writes `--kind=a --kind=b`, and an empty array writes nothing out. A `next` entry that does not parse in its own command's document leaves the 1.2 half of the row unsupported for that command and `notes` say so, where it was skipped without a word (review of `canon-0-35-check-1-2`; `atip.check.103`).
- `L1.check-order` (a claim of 1.2) says in `notes` each pair it judged, `<command>: <pair> (`<argv of the pair>` against `<argv of the earlier fault alone>`)`, and observes the run of the earlier fault alone, so a passing report shows the answers its verdict rests on (`atip.check.110`). The fake tool of the tests has a seeded violation for every order the row judges (`unknownOptionDeferred`, `rulesReversed` besides the five of 0.35).
- `atip::plan` (`canon-0-35-crate-plan`): the plan of a destructive command, its digest and the commit gate, one implementation for every tool (spec 12.2-12.8, 8.3.2). `Plan { effects, inputs }` holds the `Effect`s (`action`, `path?`, `record?`, `detail?`, and members of the tool's own) in the order the commit makes them and the `inputs` that determine them: the normalised arguments and a digest of each state and file content the plan read. The crate does not look inside `inputs`. `Plan::digest()` is `sha256:` and the lower-case hex SHA-256 of the RFC 8785 text of `{"effects": [...], "inputs": {...}}` (so the same plan has the same digest in every tool, keys in any order are one plan, any other change is another digest, and a 64-bit integer beyond ±(2^53-1) is an error, held as a string instead; a fraction is the double RFC 8785 writes), as spec 12.6 advises; **it is not the digest canon prints in 0.34**, which hashes the effects alone, with serde's field order and no prefix: canon moves to this one in `canon-0-35-plan-jcs`, and until then canon's output is unchanged. `Preview` (`planDigest`, `effects`, `committed`) is the preview's `data` and `preview_schema()` its JSON Schema, for a tool's report schema to reference. `commit_next` writes the step a preview's `meta.next` leads with: the normalised arguments as `--name=value` options (no `--input -`, no default, no environment value), then `--commit`, `--plan-digest=<digest>` and `--json`, the operands after one `--`; its `command` splits back to the tool name and `argv`. `preview_next` is the same call without the commit options. `mode(commit, plan_digest)` refuses one option without the other (`Unpaired`, whose `error` is `USAGE` or the tool's finer code, with `field` the missing option; `COMMIT_REQUIRES` are the two `requires` rules a command document lists for them) and `gate(mode, current, preview)` is `Ok(true)` for a commit of the plan whose digest is `current`, `Ok(false)` for a preview, and `Stale` (`PLAN_STALE`, exit 2, `field` `--plan-digest`, `next` the preview) for any other digest, one character off or written without the prefix included. A digest another system computed goes through `gate` as it is. `stopped_by_stale` is the `STOPPED_MIDWAY` (exit 1, not retryable) a commit gives when it meets a changed plan after some of its effects, with the reason `PLAN_STALE` and a `next` that leads with the command that reads what was done. The crate has no code that makes an effect (`atip.crateplan.01-11`).

### Changed

- **`effectNote` of the writers that refresh the index, of `subject move` and of `dashboard`** (`canon-0-35-read-writes`). `divergence accept`, `evidence add`, `evidence audit`, `artifacts store`, `review change` and `review scenario`: "refreshes stale scenario-index records first" is "refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing". `subject move`: "reads without --to: `subject move <id>` shows the subject and writes nothing; with --to it refreshes stale scenario-index records first" (a form with no `--to` has never existed: `--to` is required) is "refreshes stale scenario-index records once the transition is allowed; a refused call writes nothing". `subject show`: "refreshes the stale scenario-index cache once the subject is found; a refused call writes nothing". `dashboard`: "prints one report, then serves until signalled; regenerates .canon/dashboard-snapshot; POST /api/briefs/approve rewrites a brief" (spec 3.6: a server, not a stream; the fixture's `notRun: ["dashboard"]` keeps `atip check` from running it).
- `atip::fields::Rules` is built by `Rules::at(Minor)` or `Rules::for_minor("1.2")` (which refuses a minor the crate does not know), not by its field `v11`, which is private. 1.1 and 1.2 have the same rules (`atip.crate12.10-11`).
- **`atip check` reads a fixture invocation the tool refuses by what refused it.** An `ok`, `paged` or `fields` invocation the fixture lists to succeed and the tool refuses with exit 2 is one of two things. A refusal before any state is read (spec 11.7 steps 1 to 6) is the fixture's or the tool's fault and fails `L0.one-document`, the check that judges every `ok` invocation, as a finding of kind `ok-is-not-refused`: `USAGE` and the finer codes the tool registered for it, `UNKNOWN_COMMAND`, `COMMAND_REQUIRED`, every `INPUT_*` code, and, from L1, a code the command's document declares on a constraint or a validator (whatever the fixture's `env`) and a code `L1.domains` saw refuse an argument. Any other exit 2 code is a precondition (a credential, a backend that is not there): every check that runs the invocation is `unprovided` with a finding of kind `refused-precondition` that carries the `argv` and the `code`, and `reason` names the code, so the level is not met and the report says what to fix, where it said nothing about the checks that never got an answer (`L0.one-document`, `L0.page`, and from L1 `L1.paging`, `L1.output-data`, `L1.fields`, `L1.constraints`, `L1.domains`, `L1.numbers`, `L1.validators`). A violation the check already saw before the refusal stays a `fail`; the `CURSOR_INVALID` that `L1.paging` provokes and the `USAGE` that `L1.fields` provokes for a path nothing declares are those checks' own and are judged by them. At L0, with no command documents, only the reserved codes above count as before-state; a code the registry lacks, or the fixture has no registry for, is a precondition.
- **`L1.defaults` reads the help line an option opens, not any line that names it.** The block of `--limit` is the line that opens, behind blanks, with `--limit` or with short options before it (`-l, --limit <N>`) and goes on until the next option line or a blank line. A name in a description (`--limit` in the text of `--json`), in a usage line, in a bullet or in a sentence opens no block, so the default of `--limit` is never compared on the `--json` line and a default shown beside a mention is not another option's. A failure of `L1.defaults` reads the same default as before for every help text that did not name one option in another's description.
- **`atip` links `jsonschema` only with the new feature `validate` (off by default; `canon-0-35-crate-validate`).** `cargo tree -p atip -e normal` lists 35 crates instead of 103: 68 fewer, `jsonschema` and what only it needs; the probe tool below lists 36, `atip-check` 119. The JSON Schema validators (`atip::envelope_problems`, `error_problems`, `registry_entry_problems`, `warning_entry_problems`, `schema_doc_problems`, `schema::contract_registry`, `fields::projected_problems`, `domain::compile` and `domain::Compiled`) need it and are unchanged with it on; the vendored schemas and every constant stay without it. `atip-check`, `canon-cli` and the crate's own tests turn it on, so canon and `atip check` print the same bytes as in 0.34. **canon itself still links `jsonschema`**: `canon-fmt` (the validation of the records, used by `canon-gate`, `canon-learn` and `canon-vocab`) depends on it, so `cargo tree -p canon-cli -e normal` does not shrink (339 crates, `jsonschema` among them). `crates/atip-probe` (not published) is the smallest tool built on `atip` with its default features, and its test reads `cargo tree` to hold the claim: no `jsonschema` for it, and one for `atip-check` and `canon-cli`.
- `atip::domain::admits` judges a domain without a validator: every keyword of the profile (spec 10.7.4: `type`, `enum`, `const`, `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf`, `minLength`, `maxLength`, `pattern` with the `regex` crate, `properties`, `required`, `additionalProperties`, `items`; the annotations are ignored) is read by the crate, and the answer is the one `domain::compile` gives, which a differential test holds for every domain canon declares (about 40, with values inside and outside their bounds) and for a battery of schemas of the profile. A keyword of JSON Schema outside the profile (`anyOf`, `$ref`, `minItems`, ...) is judged by the validator when `validate` is on, and is an error that names the keyword when it is off; no canon domain uses one. A `multipleOf` of a decimal reads the numbers as the decimals they were written as, as the validator does.
- A batch element's error keeps its `reason` in `data.items[].error` when the registry holds that reason under the element's code (it was dropped before): an element that stops midway reads `STOPPED_MIDWAY` with the refusal's code as its reason, and the batch is `BATCH_INCOMPLETE` as before (`atip.midway.08`).
- **Contributors: the checker's own tests leave canon's test run** (`canon-0-35-split-atip-check`; canon and the checker do not change). canon proves its conformance with `atip check` once in CI (`just atip`, the jobs `atip-l0` and `atip-l2`); the 369 tests of the crate `atip-check` (its fake tool, one full run per violation it must notice) are the checker's. `just test`, the CI job `offline`, `scripts/check-witness.sh` and `cargo nextest run` (`.config/nextest.toml`) no longer run them; `just test-atip` and the new CI job `atip-check-tests` run them with `cargo nextest run -p atip-check --profile atip`, so every test still runs in one job (`cargo test -p atip-check` starts every test of a binary at once and `atip_checkl2input_20` missed its time limit under that load, so the recipe uses nextest). **A bare `cargo test --workspace` still runs the checker's tests**: cargo has no way to leave a workspace member out of `--workspace` but `--exclude atip-check`, so that is how the recipe and the CI job leave them out. This stays until 0.36 moves the crate to the atip repo. In `atip_check.rs` the tests that judge canon read one shared run of the checker at L1 (one per test binary under `cargo test`, one per `cargo nextest` run through a lock file in `target/tmp/atip-report/<run id>`; a run that panics fails the others at once, and directories older than a day are removed) instead of three runs; the seven tests that plant a violation keep a run of their own, so full runs in canon-cli's tests go from 11 to 9 (the compliance runs from 4 to 2). Numbers, `cargo nextest run --workspace` on one machine at the parent commit and after: the whole workspace was 4101 tests, 476 minutes of test time summed, 48 minutes on the clock; the default run is now 3732 tests, 105 summed, 11 on the clock, and the 369 moved tests are the atip profile (344 summed, 39 on the clock). A test that waits for the shared run counts the wait in its own time. `atip_validate` and `arg_rules::atip_constraints_19` are unchanged.

### Fixed

- **A refused call writes nothing, whatever the scenario index** (`canon-0-35-read-writes`; spec 8.2, 12.2). `subject show`, `subject move`, `evidence add`, `evidence audit`, `review scenario`, `review change`, `divergence accept` and `artifacts store` rebuilt a stale scenario index before they looked at the call, so a refusal that came after it (`SUBJECT_NOT_FOUND`, `SUBJECT_INVALID_TRANSITION`, `EVIDENCE_BIND_REFUSED`, `REVIEW_SCENARIO_NOT_INDEXED`, `DIVERGENCE_INVALID_ARGUMENT`, `WRITE_UNAVAILABLE`, …) left a rewritten `.canon/ledger/kind=scenario/` behind. Now they read the index the refresh would leave **in memory** and write it once the call is past its last refusal, with the record the call writes; a refused call leaves the repository, `HOME` and the temporary directory byte for byte as they were. `artifacts store --dry-run` and a repeat of an identical `evidence add` or `review` (`unchanged`) still write no index. Nothing changes for an accepted call, except that its refresh line comes after the checks and not before them.
- **`subject show` declares what it writes.** It stays a `read` command and refreshes the stale scenario-index cache once the subject is found (spec 12.1); its `effectNote` says so. In JSON mode nothing is written to stderr (the refresh is a `SCENARIO_INDEX_REFRESHED` entry of `meta.warnings`); the text mode keeps its progress line.

- `atip::split_argv` reads a backslash outside quotes the way a POSIX shell does, so it reads back what `atip::quote` writes: `split_argv(join(words.map(quote)))` is `words` for every list of words. Before, `quote("it's")` (`'it'\''s'`) split back to `it\s`, and the checker's `L0.next` reported a correct tool whose next step held a word with a single quote. A backslash makes the next character literal, a backslash and a newline join the line, and a backslash at the end of the input stays one backslash; inside single quotes a backslash is a character, and inside double quotes only `\"` and `\\` are escapes, as before. `quote`'s output does not change, so canon's `command` strings are the same bytes (`canon-0-35-crate-shell`, `atip.crateshell.01-06`).

### Upgrading
- Read `meta.contractVersion` as `"1.2"` and `data.level` as `L2`; the members you know are unchanged.
- Read `data.items[].status`, not `data.unchanged`, to learn that a batch changed nothing.
- Start a listing again without `--cursor` if you upgraded between two pages: a cursor 0.34 issued is `CURSOR_INVALID` (`FOREIGN`).
- Run a destructive preview again after the upgrade and commit the digest it prints: a 0.34 preview is `PLAN_STALE`; `planDigest` is `sha256:` and 64 hex digits.
- Pass `--providers=<list>` to `canon init` when no harness directory is detected; it never asks.
- An `atip check` fixture for 1.2 may use `notRun`, `preview`, `async` and the batch keys; `LEVEL_UNSUPPORTED` is gone.

## 0.34.0 (2026-11-02)

canon adopts atip/1 1.1.2 and meets its L1: `canon schema` is the contract's self-description, every argument declares its constraints, domain and validators, paging cursors and `--fields` follow the contract, and `atip check` runs the 28 L0 and 31 L1 checks.

### Breaking

canon adopts atip/1 **1.1.2** (https://github.com/journeyWorker/atip: spec 6.6, 7.1 to 7.6, 9.13, 10.1 to 10.13, 15.6, 15.7; `meta.contractVersion` stays `1.1`). The vendored contract schemas in `crates/atip/schema/` are the v1.1.0 ones, except `envelope.schema.json` (v1.1.1, which makes the schema itself refuse a written-out `"1.0"`), pinned by digest; `atip::envelope_problems` no longer checks `"1.0"` beside the schema. The 0.33 names below are deleted, with no aliases; every consumer in this repository (the guides the binary carries, the website in English and Korean, the dashboard, the npm launcher, the dogfood trace check, the conformance corpus, the command spec and the scenario sentences) moved to the new names in the same change. A caller written for 1.0 reads `meta.contractVersion` first; a caller that ignores unknown members (the contract requires it, 15.6) keeps working.

**The envelope and `schema`.**

| 0.33 | 0.34 |
|---|---|
| `meta.contract` alone | `meta.contract` (`atip/1`) and `meta.contractVersion` (`1.1`) on every envelope, success and failure alike; the value is never `1.0` |
| `canon schema --errors` and `--error <CODE>` answers without `data.kind` | `data.kind` is `errors` or `error`; the answer's `meta.schemaVersion` is `1.1` (so is every `canon schema` answer's: the tree, group and command shapes are in the next table) |
| no warning registry | `canon schema --warnings --json` (`data.kind` `warnings`) and `canon schema --warning <CODE> --json` (`data.kind` `warning`): rows are `{code, meaning, fix}`, with no exit and no retryability. `canon schema <path>`, `--errors`, `--error`, `--warnings` and `--warning` exclude one another (`USAGE`) |
| a warning-only code is an error registry row with `exit: 1` | it left the error registry: `canon schema --errors` no longer lists it and `canon schema --error <CODE>` on it is `USAGE` (`field` `--error`, `hint` `canon schema --warning <CODE> --json`). **A 1.0 caller that looked a warning code up with `--error` no longer finds it there: read `--warnings` first.** The codes that moved are listed below |
| `UNKNOWN_ERROR_CODE` (`canon schema --error NOPE`) | `USAGE`, `field` `--error`, `received` the code, `hint` `canon schema --errors --json` (the same for an unknown `--warning` code: `field` `--warning`) |

The warning-only codes that moved to the warning registry (45): `BRIEF_ADOPTION_UNAPPROVED`, `BRIEF_DRAFT_PENDING`, `BRIEF_OVERRIDE_ON_RECORD`, `BRIEF_UNAPPROVED_NOT_ENFORCED`, `DASHBOARD_SNAPSHOT_UNAVAILABLE`, `DISPATCH_DIFF_RECORDS_UNAVAILABLE`, `DISPATCH_RUN_COPIES_DIVERGE`, `DISPATCH_TIER_NOT_PERSISTED`, `LEDGER_KIND_ROUTED_AWAY`, `LEDGER_NO_SCENARIOS`, `LEDGER_RECORDS_UNREADABLE`, `LEDGER_ROLLBACK_NOT_RESTORED`, `LEDGER_UNREADABLE`, `LEGACY_GUIDE_STALE`, `LEGACY_STATE_FOUND`, `OLD_BRIEF_FORMAT_FOUND`, `OLD_LAYOUT_FOUND`, `OVERRIDE_REASON_UNUSED`, `OVERRIDE_RECORDED`, `OVERRIDE_REFUSAL_WAIVED`, `POLICY_MISSING`, `POLICY_NOT_APPROVED`, `POLICY_SPEC_COVERAGE_ABSENT`, `POLICY_SPEC_COVERAGE_INVALID`, `POLICY_UNREADABLE`, `QUERY_PLUGIN_DIAGNOSTIC`, `REFERENCES_UNCHECKED`, `REPORT_TIER_NOT_READ_DIRECTLY`, `RETRIEVE_REGIME_FELL_BACK`, `REVIEW_RECORDS_UNMIGRATED`, `ROLE_UNKNOWN_RECORDED`, `SCENARIO_INDEX_CHECK_FAILED`, `SCENARIO_INDEX_NOT_REFRESHED`, `SCENARIO_INDEX_REFRESHED`, `SCENARIO_SUBJECT_UNKNOWN`, `SEARCH_GITIGNORE_MISSING`, `SEARCH_INDEX_IN_MEMORY`, `SEARCH_INDEX_REBUILT`, `STRATEGY_DEMOTED`, `SUBJECT_OVERRIDE_ON_RECORD`, `SUBJECT_REOPENED`, `TASK_PROOF_IS_CANON_COMMAND`, `TASK_REIMPORT_INCOMPLETE`, `TASK_STATUS_NOT_REFRESHED`, `UNKNOWN_ROLE_IGNORED`.

These codes are in both registries, with the same meaning, because the same situation is an error in some invocations and a warning in others (spec 7.5.3): `CONFIG_MISSING`, `CONFIG_UNREADABLE`, `DISPATCH_MANIFEST_MISMATCH`, `DISPATCH_MANIFEST_UNREADABLE`, `LAYOUT_MIGRATION_REQUIRED`, `POLICY_APPROVAL_UNREADABLE`, `POLICY_CHANGED_SINCE_APPROVAL`.

**Reasons.** `error.reason` is a member of the error (spec 7.1, 7.6) and the registry lists the reasons of a code in `reasons: [{reason, meaning, fix}]` (`canon schema --errors`, `--error INPUT_INVALID`). A reason never changes the code's exit or `retryable`; an error without one is still complete.

| 0.33 | 0.34 |
|---|---|
| `error.x-canon.reason` `unreadable` (`INPUT_INVALID`, `field` `--input`) | `error.reason` `UNREADABLE` |
| `x-canon.reason` `tty` | `STDIN_TTY` |
| `x-canon.reason` `empty` | `EMPTY` |
| `x-canon.reason` `syntax` | `NOT_JSON` (the source is not JSON), or `NOT_OBJECT` (it is JSON, but the document or an item of a batch is not an object) |
| `x-canon.reason` `batch-unsupported` | `BATCH_UNSUPPORTED` |
| a fault in the document (pointer `field`) had no reason | `UNKNOWN_KEY` (a key that is no option of the command), `FLAG_ONLY_KEY` (a key that names a flag-only option), `INVALID_VALUE` (a value of the wrong type, outside its closed set, or `null`) |
| `INPUT_TOO_LARGE` had none | `TOO_MANY_BYTES` (the source is over 8 MiB), `TOO_MANY_ITEMS` (a batch is over 10000 items) |

**Wrong calls.**

| Call | 0.33 | 0.34 |
|---|---|---|
| an empty value (`canon finding add --change ""`) | `USAGE` without `received` | `USAGE` with `received: ""`; a value that was never sent still has no `received` |
| `canon finding --repo . --json`, `canon finding --as planner --json` (a tool-wide option after a group word) | `USAGE` | `COMMAND_REQUIRED`, `expected` the commands of the group; `--repo` and `--as` do nothing on a group and are not an error there (`canon finding --repo . list …` runs `list` with `--repo .`). `canon finding --bogus` and `canon finding --repo --json` (no value) are still `USAGE` |
| a `USAGE` that cannot name its argument | any hint | no `field`, and `hint` is `canon schema <command> --json` (`canon schema --json` when no command resolved) |
| `canon retrieve` with no scope | hint prose that started with `canon retrieve …` and went on in a sentence | hint `canon retrieve --for-role <ROLE> --domain <DOMAIN>` |
| `canon subject move <S> --to verifying` without `--reason` | hint with a lowercase placeholder | hint `canon subject move <S> --to verifying --reason <REASON> --as <ROLE>` |

A hint is now exactly one of a command line, a template with `<UPPER_CASE>` placeholders, or one sentence of prose; a hint that starts with `canon ` holds that one command line and nothing else (spec 7.1.2). A test reads every hint in the sources and in the conformance corpus and holds it to that.

**Consumers.** The dashboard's briefs page, the npm launcher and `evals/dogfood/trace_check.py` read only the members they know, skip an enum string they do not know (an approval `outcome`, a finding `severity`) instead of rejecting the document, and have tests that feed them a document with members and values from a later minor (contract 15.6). The guides teach the same.

**`canon schema` is the L1 self-description.** The answers are the contract's documents (spec 10): a `tree`, a `group` and one `command` document per command, with the names of atip/1 and nothing else. The names below are deleted with no alias; `docs/cli/canon.cli.json` (the spec file), the skills, the website in English and Korean, `canon context`, the dogfood trace check, the design notes and the conformance corpus all read the new names, and a test fails when one of them reads an old name.

| 0.33 | 0.34 |
|---|---|
| `canon schema --json`: `data` is `{commands, role?}`, a flat list of the 78 commands, each `{command, effect, about, roles, ...}` | `data.kind` is `tree`, `data.level` is `L1`, and `data.commands` lists the 27 groups and the 78 commands once each, a group before its commands. An entry is `{command, path, kind, summary}`, and a command also has `effect` and `x-canon.roles`. The top-level `role` is gone: `--as <ROLE>` still keeps only that role's commands and the groups that hold one, and says so in `data.x-canon.as` (`{"as": "reviewer"}`; an unfiltered tree has no `x-canon`), and `CANON_ROLE` still never filters |
| `about` | `summary` (a group has one too) |
| `roles` (a member of a command) | `x-canon.roles` (an extension member, spec 10.12; empty for the three human-only acts) |
| `canon schema finding` (a group word) was an unknown path or an empty answer | a `group` document: `{kind: "group", command, path, summary, commands}` with the direct children |
| `canon schema <COMMAND> --json`: `{command, effect, nodeKind, supportsJson, about, aliases, arguments, options, requiredOneOf, exits, errorCodes, outputs, inputs, examples, roles}` | `{kind: "command", command, path, summary, effect, idempotency?, effectNote?, operands, options, errors, outputs, input?, examples, schemas, x-canon}` |
| `nodeKind` (`leaf` or `group`) | `kind` (`command` or `group`) |
| `supportsJson` | none: every command takes `--json`, and its option says `flagOnly: true` |
| `aliases` of a command | none (canon has no command alias) |
| `arguments` | `operands`, each `{name, valueName, valueType, required, variadic, default, help}`; the name is the bare noun (`change`, not `change_ids`) |
| an option's `kind` (`value` or `flag`) | `valueType`: `switch`, `count`, `string`, `integer`, `number`, `path`, `enum` or `json`, read from the clap action and value parser. A parser canon wrote itself is listed with its type in `CUSTOM_PARSERS`; an argument with one that is not listed fails the generation |
| an option's `default` was an array of strings, `[]` for none, `["."]` for `init --repo`; `--limit` printed `[]` although its help said 100 | the typed default: `100`, `25`, `"."`, `false` for a switch, `0` for a count, an array for a repeatable option, `null` for none or for a required option. A default computed at run time is `null` with `defaultNote` (`--repo`: the nearest ancestor directory holding a canon.yaml). Every `[default: X]` of `--help` is the document's default, and the other way round |
| an option's `aliases`, `conflictsWith`, `requires`, and an operand's `arity` | none: the relations are `constraints` of `canon-0-34-atip-constraints` |
| `requiredOneOf` of a command | none in `canon schema` (the guides read clap's declaration); `argumentsRef` schemas carry it as `oneOf` |
| `--actor`'s environment variable was in its help text | `env: "CANON_ACTOR"` |
| options that cannot be given in an `--input` document were found by trying | `flagOnly: true` on `json`, `input`, `commit`, `plan-digest`, `repo` and `as` |
| `exits` (each row a code and a meaning) | none: a command's exits are 0 and the exit of each code in its `errors`; the registry (`schema --errors`) says what a code exits |
| `errorCodes` | `errors`: every code the command can emit, with the reserved ones of the features it has (`INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE` with `--input`, `BATCH_INCOMPLETE` with a batch, `PLAN_STALE` with `--commit`, `CURSOR_INVALID` with `--cursor`) |
| `outputs[].report` (a name) | `outputs[].schemaRef` (`#/schemas/<Name>`); `kind`, `schemaVersion`, `mediaType` (an artifact) and `batch` stay; an output that is one of several says `when`; no two outputs share a `schemaRef` (`brief approve` has three, `init` two) |
| `dashboard` declared a `stream` output | one `report` output: its `--json` is one envelope. A `stream` is for NDJSON event lines only |
| every report schema in one top-level `schemas` map of the spec file, each with its own `$id` and `$defs` | each command document holds the schemas its refs name in `schemas`: the `$defs` of a report are siblings, every reference is `#/schemas/<Name>`, and no member has an `$id` |
| `inputs[]` (a list of one: `schemaRef`, `batch`, `maxBytes`, `example`, `batchExample`) | `input` `{option, schemaRef, argumentsRef, batch, maxBytes, maxItems?, example}` on the 47 commands that take `--input`. `schemaRef` is the fragment schema of one document (no root `required`, no flag-only key, `additionalProperties: false`, an integer is a number or a numeric string); the 30 schemas that had `required` are now `argumentsRef`, the schema of the arguments after the document is merged with the command line. `example` is one complete valid document; `batchExample` is gone (an array of the example is a batch) |
| one example per command, without `--json`, or with it before the path | `examples`: complete calls that end with `--json` after the path, no placeholder, no `--input`; a test parses each with the real parser |
| the first line of `canon --help` was the introduction | `Agents: "canon schema --json" describes every command as JSON.`, on the root, every group and every command; the introduction is below it |
| `specVersion` `"1"` and a spec file of `commands` (nodes), `globalOptions`, `schemas` | `specVersion` `"2"`: `tree` and `commands` (one command document each, byte-equal to `canon schema <COMMAND> --json`'s `data`); the global options are in each command's `options` |
| `canon schema`'s own `data` had no `kind` for a listing or a command | `data.kind` is `tree`, `group` or `command`; `meta.schemaVersion` is `1.1` |
| an unknown path: exit 2, `UNKNOWN_COMMAND`, message with the nearest matches | exit 2, `UNKNOWN_COMMAND`, `expected` the valid words where the path went wrong, `suggestions` the nearest of them; a path under a command (`schema finding close now`) is the same refusal without `expected` (no word is valid there); `field` is `command` in both |
| `canon schema <GROUP> --as <ROLE>` listed every child of the group, including commands the role's tree omits | the group document lists the children of the role's tree and names the role in `x-canon.as`; a group that holds no command of the role is `UNKNOWN_COMMAND` (field `command`, `expected` the groups the role's tree lists there) |
| `--as` and `--skills-source` read `CANON_ROLE` and `CANON_SKILLS_SOURCE` without saying so | each command's document declares the variables it reads: `env: "CANON_ROLE"` on `--as` and on attribution `--role`, `env: "CANON_SKILLS_SOURCE"` on `--skills-source` of `skills install`, `skills check` and `skills doctor`, `env: "CANON_ACTOR"` on `--actor` of `brief approve`, `migrate` and `policy approve` (spec 16.3) |
| `canon schema` warned `UNKNOWN_ROLE_IGNORED` about a bad `CANON_ROLE` | `canon schema` does not read `CANON_ROLE` at all (spec 10.2.2, 16.3): its `--as` declares no `env`, and the answer is byte-equal with and without the variable. `canon context` and `canon skills show` still warn |
| `skills install|check|doctor --providers` had no `defaultNote` although the help describes the default | `defaultNote` says how it is found |

**`atip check`.** The `atip-check` crate (19 L0 checks in 0.33) now runs the 28 L0 checks of atip/1 1.1 (https://github.com/journeyWorker/atip, tag v1.1.0, `approaches/checker.md`). A fixture written for 0.33 needs the changes below; nothing is read under the old name.

| 0.33 | 0.34 |
|---|---|
| 19 L0 checks (15 MUST, 4 SHOULD) | 28 L0 checks: the 19 plus `L0.envelope`, `L0.contract-version`, `L0.stderr-result`, `L0.stderr-quiet`, `L0.no-prompt`, `L0.registry`, `L0.usage-hint`, `L0.hint-form`, `L0.global-on-group`; a claim of 1.1 leaves 27 applicable (21 MUST, 6 SHOULD: `L0.contract` is a 1.0 rule), a claim of 1.0 leaves 27 (`L0.hint-form` does not apply) |
| the envelope schema was judged inside `L0.no-null`, `L0.ok-exit` and `L0.contract` | `L0.envelope` judges the envelope schema; `L0.no-null` only `null` in `meta` and `error`; `L0.ok-exit` only the exit, `ok` and `retryable` against the registry; `L0.contract-version` the members of a later minor |
| `L0.no-env-switch` failed a probe that waited for input | `L0.no-prompt` runs the fixture's `missingValue` invocation on a terminal; `L0.no-env-switch` no longer waits for input |
| stderr judged by `L0.ok-exit`, `L0.unknown-command`, `L0.version` and others | `L0.stderr-result` (MUST: the error or the result on stderr) and `L0.stderr-quiet` (SHOULD: anything else on stderr in JSON mode) own it; `L0.version` still needs an empty stderr |
| registry rows `{code, exit, retryable, meaning, fix}` | `{code, exit, retryable, reasons?}`: names only, no prose; a row with `meaning` or `fix` is `FIXTURE_INVALID` |
| `atip check --bin <b> --level L0 --fixture <f>` | the same, plus `--contract <MAJOR.MINOR>` (`1.0` or `1.1`); the claim is `--contract`, else the fixture's `contractVersion`, else `1.0`; two that differ are `USAGE` and no binary runs |
| `FIXTURE_INVALID` without a reason | `FIXTURE_INVALID` has the reasons `NOT_JSON`, `SETUP_FAILED`, `UNREADABLE`, `WRONG_SHAPE` (`error.reason`) |
| the checker's own envelopes: `meta.contract` | also `meta.contractVersion: "1.1"`, `error.reason` where a code has reasons, and the warning `SHOULD_FAILED` in `meta.warnings` when a SHOULD check failed and the level is met |
| `data` of a run: `level`, `passed`, `checks` | also `data.contractVersion`, the minor the checks judged |
| a fixture of a check that lacks an entry it needs: `unprovided` | unchanged, and a violation the run saw is `fail` whatever the fixture lacks |

**`atip check --level L1`.** `atip check` opens L1 (the self-description, the arguments and the data) of atip/1 1.1.2 (https://github.com/journeyWorker/atip, tag v1.1.2, `approaches/checker.md`); `L2` is still `LEVEL_UNSUPPORTED` and its hint says 0.35. A run at L1 is the 28 L0 checks and 31 L1 checks (25 MUST and 6 SHOULD for a 1.1 claim; the report's `data.level` is `L1`). The checks that judged what L1 now owns change as follows.

| 0.33 and the L0 of 0.34 | 0.34 |
|---|---|
| `--level L1` is `LEVEL_UNSUPPORTED` (hint: 0.34) | `--level L1` runs; `--level L2` is `LEVEL_UNSUPPORTED` with `expected` `["L0", "L1"]` and the hint that L2 arrives in 0.35 |
| `schema` was not read; a fixture needed no `schema` entry | an L1 run reads `schema --json`, `schema <path> --json` for every tree entry, `--errors`, `--error`, `--warnings` and `--warning`; a tool that claims L1 without `schema` fails `L1.tree` |
| `L0.page` and the `L1.paging` it points to: whether a tool pages was learned from `--cursor x` on the fixture's commands, and a paging tool with no paging call was `unprovided` | `commands.<id>.paged` lists invocations that return `meta.page.nextCursor`; from L1 the command documents decide which commands page (a command whose document declares `--cursor` does), at L0 the answer to `--cursor x` does (the code of `L0.unknown-option` with `field` `--cursor` is a command that does not page, `CURSOR_INVALID` is one that does). A paging command with neither a `paged` entry nor an observed `nextCursor` is `unprovided`; `unsupported` only when no command pages; a command the fixture does not list never makes either `unsupported` |
| the fixture's `registry` was compared with `schema --errors` and `warnings` with `schema --warnings` | `"registry": "from-schema"` takes both from the tool and compares nothing (`L0.registry` then checks only that every emitted code, reason and warning is one the tool prints); a fixture with it has no `warnings` member; a tool without `schema --errors` makes `L0.ok-exit` and `L0.registry` `unprovided` |
| `L0.global-on-group` failed a group that ran | from L1 a group that is not refused with `COMMAND_REQUIRED` is `L1.groups-not-runnable`'s failure and `L0.global-on-group` is `unsupported` for it |
| `L0.registry` judged the reasons of an entry against the registry-entry schema and compared the entry `--error <CODE>` prints with the list's, reasons included | from L1 the reasons of an entry (their form, no `exit` or `retryable` of their own, the same in the list and the entry) are `L1.reasons`'; `L0.registry` judges the rest |
| `USAGE` in an expected result | `USAGE` or its registered finer replacement (`UNKNOWN_OPTION`, `OPTION_REQUIRED` with exit 2) in the L1 checks (spec 7.2.2) |
| `FIXTURE_INVALID` reasons `NOT_JSON`, `SETUP_FAILED`, `UNREADABLE`, `WRONG_SHAPE` | also `PREPARE_FAILED` (a `prepare` program of the fixture did not exit 0, did not start, ran over the time limit or is the binary under test: the run stops and reports no check) |
| `data` of a run had no record of how the state was made | `data.prepare` lists every `prepare` step with its argv, so whoever reviews a level claim sees what was made outside the tool |
| `L0.page`: a listed command that answered `--cursor x` with exit 0, or refused it with another code or field than a non-paging tool's and `CURSOR_INVALID`, was inconclusive | it is read as paging (the cautious reading, contract 1.1.2): without a `paged` entry and an observed `nextCursor` the check is `unprovided` |
| `L0.registry` with `"registry": "from-schema"` and no `schema --errors` was `unprovided` | `unsupported`; only `L0.ok-exit`, the one check that then needs the registry, is `unprovided` |

The 31 L1 checks (`L1.tree`, `L1.no-state`, `L1.walk`, `L1.quoted-path`, `L1.schema-errors`, `L1.registry`, `L1.reasons`, `L1.reasons-reserved`, `L1.warnings`, `L1.reserved-applicable`, `L1.codes-known`, `L1.groups-not-runnable`, `L1.grammar`, `L1.depth`, `L1.one-meaning`, `L1.one-meaning-values`, `L1.examples`, `L1.example-runs`, `L1.constraints`, `L1.domains`, `L1.patterns`, `L1.numbers`, `L1.validators`, `L1.output-data`, `L1.next`, `L1.hint-command`, `L1.help-line`, `L1.defaults`, `L1.deterministic`, `L1.paging`, `L1.fields`) judge, for every command the tree names, the documents against `schema-doc.schema.json` and the rules of spec 10.13 that JSON Schema cannot say (the ones `scripts/check.ts` of the contract implements, ported to Rust), and probe what the documents declare with real invocations: one invocation per rule group of each `constraints` list, values at each bound of each `domain`, the two numbers beyond the safe integers, every validator's `rejects`, `--limit 1` and the next page, a reused cursor with a changed argument, `--fields` selections. A probe is made only for `read` commands and writes the fixture lists (contract 1.1.2: a write no `commands` entry lists is outside what `L1.constraints`, `L1.domains` and `L1.validators` probe, so it never makes one of them `unprovided`); each of those three checks carries `unlisted`, the ids of the write and destructive commands no entry covers, as information that changes no result, so a fixture cannot hide a write silently. A constraint that every violating invocation also breaks another declared rule for is `entailed`, with the rules named; equivalent rules are one test and fail when their codes differ. `L1.patterns` compares the ECMAScript (`u`, the `regress` crate) and Rust `regex` readings of every published pattern and passes a difference only as a verified Unicode-version difference (one code point, a pattern with a category, each engine's own tables giving it different categories), naming both Unicode versions and the code point; the contract's `scripts/regex-cases.json` (v1.1.2) is the evidence that `regress` answers as Bun does.

**Arguments declare what they accept: `constraints`, `domain` and `validators`.** Every command document lists the relations between its arguments, the restrictions of each argument's own value and the other checks that read no state (spec 10.7.4, 10.7.5, 10.8), and a test drives every one of them through the real parser, so a declaration cannot be false: a call that breaks exactly one rule is refused with the rule's code, exit 2, a `field` that is one of its arguments, and writes nothing; a call that meets it is not refused for it; a value just inside a domain is accepted and one just outside is refused with the code the document names; every validator's `rejects` call is refused with its code in an empty directory, with no repository and no `setup`; every `example` meets the constraints and domains of its command. A survey of the sources fails when a handler refuses an argument that no document declares and no table classifies (a check that reads state is classified as a precondition and is never declared). The tables are `crates/canon-cli/src/arg_rules/`; what clap says through its public getters (`conflicts_with`, `ArgGroup`) is read by `atip::constraint::clap_rules`, not restated.

| 0.33 | 0.34 |
|---|---|
| clap's `requires` and `conflicts_with` were read from the `Debug` text of a clap argument (`atip::project::relations`) and listed as `conflictsWith` and `requires` on the option and `requiredOneOf` on the command | deleted: a command document's `constraints` is the one list of relations, and the guides and the syntax lines are drawn from it. `atMostOne` for a set whose members all conflict pairwise (`init`: `--check` with each of the others, `--policy` with `--no-policy`), `exactlyOne` for a required group (`review scenario`: `--upstream-ref`, `--original-spec-ref`), `requires` for `--commit`/`--plan-digest` in both directions |
| `evidence add`'s `--task`, `--scenario`, `--all-scenarios`, `finding close`'s `--reason`, `retrieve`'s `--regime` or `--domain`, a calendar date, a lower bound on `--round` were known only to the handler | declared with the code the handler gives (`EVIDENCE_INVALID_ARGUMENT`, `FINDING_REASON_REQUIRED`, `USAGE`): `atLeastOne`, `exactlyOne`, `requires`, `forbids` with `if.in` on a value, domains, validators |
| no `domain` | `domain` on every string, path and integer argument with a restriction: `minimum`/`maximum` for a number (the Rust integer type's bounds are in it: a `u32` is `{minimum: 0, maximum: 4294967295}`; `--round` and `--seq` `minimum: 1`, `--limit` and `--max-artifact-mib` `minimum: 1`), `minLength`, `maxLength` and `pattern` for text: `pattern` is `^…$` of the restricted I-Regexp of the contract, compiles with the Rust `regex` crate, and is a necessary condition (a value outside it is always refused; a value inside may still be refused by a validator or by state). Every id kind (change, subject, project, scenario, task, role, session, run, review, strategy), the time shape of the 12 time options, non-blank and one-line texts, `NAME@VERSION`, `FORMAT:PATH`, `--digest`, `--regime`, `trace`'s operand, `--language`, `--providers` have one |
| no `validators` | `validators` for what neither can say, each with `rejects` calls: the calendar (`2026-02-30`) of each of the 12 time options (`--since`, `--before`, `--after`, `--expiry`, `--as-of`, `--approval-at`), `--role` against the role of `--regime` (`retrieve`, `dispatch begin`), `--status` against the kind (`query`), a blocker or should-fix `finding add` with `--introduced-rev` or `--introduced-unknown`, the digests of a relayed `brief approve`, `--artifact` scopes, the window of `export` |

New refusals. These are the only calls that were accepted in 0.33 and are refused now:

| Call | 0.33 | 0.34 |
|---|---|---|
| `canon export --kind change --before 2026-01-02 --after 2026-02-01` (`--after` later than `--before`) | exit 0, an empty export | exit 2, `USAGE`, `field` `--after`, before any read or write (also with `--dry-run` and `--output`); an equal pair is still an empty window |
| `--max-artifact-mib`, `--interval-secs`, a paging `--limit` or `retrieve --limit` above 9007199254740991 (2^53-1), for example `--max-artifact-mib 9007199254740993` | read as a 64-bit integer | exit 2, `USAGE`, `field` the option; nothing is rounded into range. `9007199254740991` is still accepted; a negative value was and is refused (`--limit -1` now names `--limit` instead of the `-1` clap read as a flag: every integer option takes a negative number as its value, so the refusal names it), and `-0` is the integer 0 (`--interval-secs -0`, `retrieve --limit -0`), as in the contract's integer grammar |

Step 6 of 11.7 (spec 10.8) runs in one order, for every invocation, before any precondition or state read: required, then each `domain`, then each constraint in the order the document lists them (clap's relations, then the tables'), then each validator; the first failure ends the call. The declarations are the enforcement: the domains and constraints of a command (`arg_rules::enforce`, `validators::check`) are evaluated from the tables themselves, so a rule or a domain that carries the command's own code (`FINDING_INVALID_ARGUMENT`, `EVIDENCE_INVALID_ARGUMENT`, `DIVERGENCE_INVALID_ARGUMENT`, `SUBJECT_INVALID_ARGUMENT`, `FINDING_REASON_REQUIRED`, `TRACE_OPERAND_INVALID`, ...) answers the same in an empty directory and in a configured repository (it used to answer `CONFIG_MISSING`, or the missing file, or `PLAN_SOURCES_MISSING`). The same stage enforces the relations clap skips when the argument a `requires` names conflicts with one present: `migrate --backup F --relayed-via ask` and `migrate --revert --commit --plan-digest D --actor x` are `USAGE` naming `--revert` and `--relayed-via`. The message of such a refusal is generated from the declaration (`` `--disposition` is rejected or deferred, which needs `--reason` ``) where the handler's own sentence used to be; the handlers' checks are still there for the arguments the declarations do not say. A violation's `field` is the first argument of the rule at fault in the rule's own order, an operand by its value name: for `atMostOne` the first given of `names` (`finding add --introduced-rev R --introduced-unknown` names `--introduced-rev`), for `requires` the first missing of `then`, for `forbids` the first given of `then`. A validator runs after them: `evidence add --all-scenarios --scenario S --artifact A=f` is the `forbids` of `--scenario`, not the `--artifact` scope validator. The validators that were in a handler after the repository was found run before it (`validators.rs`): `brief approve`'s digests and the relay checks of `brief approve` and `policy approve`, `evidence add` and `evidence audit`'s `--class audit` and `--artifact` scopes, `finding add`'s checks, `export`'s window, `query`'s `--status` and `--kind`. The relay role check is the first relay validator, so `brief approve --relayed-via ask --actor 'a b'` with no role declared answers `USAGE` about the role (field `--relayed-via`), and the `--actor` word check comes after it. A call that broke an earlier check of the same command and a later moved one keeps its answer, except `evidence add` reports a broken `--artifact` scope before a blank `--ref`, and the `--project` default.

The environment is a stateless input (spec 11.7), so what it fills is declared and checked before any state is read. `--as` and, on `brief approve`, `policy approve` and `migrate`, `--actor` carry `env` (`CANON_ROLE`, `CANON_ACTOR`); a constraint does not count an environment value as "given" (`--actor` still `requires` `--relayed-via`). A relayed approval (`brief approve`, `policy approve`, `divergence accept`, `migrate`) has three validators over `--relayed-via`, all `USAGE`: a role is declared (`--as` or `CANON_ROLE`), the actor is named (`--actor` or `CANON_ACTOR`; not on `divergence accept`, whose `--actor` is required) and is one word, and `--approver` and `--note` are not blank. `--approver` and `--note` of `brief approve` and `policy approve` are no longer a `domain`: the blank human answer is `APPROVAL_INCOMPLETE` (`POLICY_APPROVAL_REFUSED` for the policy's approver) and a blank relayed answer is `USAGE`, which one domain cannot say; each has a validator with its own code. The refusals of `divergence accept` and `migrate` for these now come before `CONFIG_MISSING` too. `--input` twice is `USAGE` (`field` `--input`); an array on a command that takes no batch is `INPUT_INVALID`, reason `BATCH_UNSUPPORTED` (step 1, declared by `input.batch`, not a validator); `--input -` beside another option whose value ends in `-` (`evidence add --report junit:-`, `--artifact -`) is `USAGE`, `field` the one given later on the command line, and no document declares it. `--fields` with a batch is refused by the batch output's own declaration, which has no `fields` (spec 6.10).

`EVIDENCE_APPROVAL_INVALID` is one code (exit 2) with two reasons in the registry: `MALFORMED` (the four approval options do not go together, the approver is not one trimmed line: raised from the arguments alone, before any state is read, so it now also answers in a directory with no repository) and `SIGNATURE_MISMATCH` (the signature file is missing or unreadable, is not armored text, no `allowed_signers` verifier is pinned, the approval policy is malformed, or the signature does not verify). A caller that read the code alone reads the same; `error.reason` says which.

A refusal names the argument at fault in `field` (spec 7.1.1): an option as written, an operand by its value name with no brackets.

| Call | 0.33 `field` | 0.34 `field` |
|---|---|---|
| a bad operand value, for example `canon subject show Bad_Id` | `<SUBJECT_ID>` | `SUBJECT_ID` |
| `canon format` with a bad directory, `canon search ""`, `canon trace nonsense`, `canon context-pack show <bad id>` | `dir`, `text`, `id`, `<PACK_ID>` | `DIR`, `TEXT`, `ID`, `PACK_ID` |
| a missing required argument or group member (for example `evidence add --report-case x` without `--report`) | the first argument clap listed | the argument the rule at fault names (`--report`) |
| `canon retrieve --regime R --subject S` (no `--domain`) | `--regime` | `--subject` |
| the handler refusals of a declared relation, domain or validator (`--round 0`, a blank `--summary`, `--reason` missing, an `--artifact` scope, a blank `--approver`, ...) | none | the option |

A batch runs the whole stateless stage on every element (domains, constraints, validators, spec 11.11) before any element's own dry run or write: a stateless fault in any element is exit 2 with `field` `/items/<i>/<key>` and nothing written, also in a directory with no repository (`export`, `artifacts store`, `ingest records`, `ingest sessions` used to answer the first element's `CONFIG_MISSING`). The calendar of every time option (including `--expiry` and `--as-of` of `divergence`), the form of `--surface-ref` and `--introduced-rev self` are validators of that stage, after the domains and the constraints, not clap's value parsers. An integer refusal names the declared bound (`--round must be an integer of at least 1`).

The 64-bit integer options are `--max-artifact-mib` (`artifacts store`, `evidence add`, `evidence audit`, `review scenario`, `review change`), `--interval-secs` (`ingest sessions`, `ingest records`), the paging `--limit` (`query`, `export`, `finding list`, `divergence list`) and `retrieve --limit`. The 32-bit and 16-bit options (`--round`, `--seq`, `--port`, `--expand`, `--timeout`, `search --limit`) are bounded by their Rust type, which their `domain` states; nothing new is refused for them.

The relations declared in 0.34 (every command with a rule or a validator; a domain is listed in `canon schema <command> --json` under the option):

| Command | Constraints and validators |
|---|---|
| `artifacts move` | requires: `--commit` → `--plan-digest`; requires: `--plan-digest` → `--commit` |
| `brief approve` | requires: `--actor` → `--relayed-via`; requires: `--digest` → `--relayed-via`; validator `--relayed-via`, `--as` (`USAGE`); validator `--relayed-via`, `--actor` (`USAGE`); validator `--relayed-via`, `--approver`, `--note` (`USAGE`); validator `--approver`, `--note` (`APPROVAL_INCOMPLETE`); validator `--relayed-via`, `--digest`, `--change` (`USAGE`); validator `--digest` (`USAGE`) |
| `dispatch begin` | requires: `--skill-digest` → `--skill` (`DISPATCH_INVALID_ARGUMENT`); validator `--role`, `--regime` (`DISPATCH_ROLE_REGIME_MISMATCH`) |
| `divergence accept` | requires: `--approver` → `--relayed-via`; requires: `--note` → `--relayed-via`; validator `--expiry` (`USAGE`); validator `--relayed-via`, `--as` (`USAGE`); validator `--relayed-via`, `--approver`, `--note` (`USAGE`) |
| `divergence add` | atMostOne `--promote`, `--no-promote`; requires: `--state` = `deferred` → `--reason`, `--expiry` (`DIVERGENCE_INVALID_ARGUMENT`); validator `--expiry` (`USAGE`) |
| `divergence defer` | validator `--expiry` (`USAGE`) |
| `divergence list` | atMostOne `--limit`, `--all`; validator `--as-of` (`USAGE`) |
| `evidence add` | atMostOne `--promote`, `--no-promote`; atLeastOne `--class`, `--report`; atLeastOne `--ref`, `--report`; atLeastOne `--task`, `--scenario`, `--all-scenarios` (`EVIDENCE_INVALID_ARGUMENT`); forbids: `--all-scenarios` → `--scenario`, `--task`, `--report-case`, `--approver`, `--approval-role`, `--signature-file`, `--approval-at` (`EVIDENCE_INVALID_ARGUMENT`); requires: `--all-scenarios` → `--report` (`EVIDENCE_INVALID_ARGUMENT`); requires: `--report-case` → `--report` (`EVIDENCE_INVALID_ARGUMENT`); requires: `--command-result` → `--summary` (`EVIDENCE_INVALID_ARGUMENT`); requires: `--approver` → `--approval-role`, `--signature-file`, `--approval-at` (`EVIDENCE_APPROVAL_INVALID`); requires: `--approval-role` → `--approver`, `--signature-file`, `--approval-at` (`EVIDENCE_APPROVAL_INVALID`); requires: `--signature-file` → `--approver`, `--approval-role`, `--approval-at` (`EVIDENCE_APPROVAL_INVALID`); requires: `--approval-at` → `--approver`, `--approval-role`, `--signature-file` (`EVIDENCE_APPROVAL_INVALID`); validator `--approval-at` (`USAGE`); validator `--surface-ref` (`USAGE`); validator `--class` (`EVIDENCE_INVALID_ARGUMENT`); validator `--artifact`, `--scenario`, `--all-scenarios` (`EVIDENCE_INVALID_ARGUMENT`) |
| `evidence approval-payload` | atLeastOne `--task`, `--scenario` (`EVIDENCE_REFUSED`); validator `--approval-at` (`USAGE`); validator `--surface-ref` (`USAGE`) |
| `evidence audit` | atMostOne `--promote`, `--no-promote`; requires: `--report-case` → `--report` (`EVIDENCE_INVALID_ARGUMENT`); requires: `--command-result` → `--summary` (`EVIDENCE_INVALID_ARGUMENT`); validator `--artifact`, `--scenario` (`EVIDENCE_INVALID_ARGUMENT`) |
| `export` | atMostOne `--limit`, `--all`; validator `--before`, `--after` (`USAGE`); validator `--after`, `--before` (`USAGE`) |
| `finding add` | atMostOne `--promote`, `--no-promote`; atMostOne `--introduced-rev`, `--introduced-unknown` (`FINDING_INVALID_ARGUMENT`); requires: `--resolution-rev` → `--disposition` (`FINDING_RESOLUTION_REV_UNEXPECTED`); forbids: `--disposition` = `open`/`rejected`/`deferred` → `--resolution-rev` (`FINDING_RESOLUTION_REV_UNEXPECTED`); validator `--severity`, `--introduced-rev`, `--introduced-unknown` (`FINDING_INTRODUCED_REQUIRED`); validator `--introduced-rev` (`USAGE`) |
| `finding close` | atMostOne `--promote`, `--no-promote`; requires: `--disposition` = `rejected`/`deferred` → `--reason` (`FINDING_REASON_REQUIRED`); forbids: `--disposition` = `open`/`rejected`/`deferred` → `--resolution-rev` (`FINDING_RESOLUTION_REV_UNEXPECTED`) |
| `finding list` | atMostOne `--limit`, `--all` |
| `ingest plans` | requires: `--dialect` → `--plan-source`; requires: `--plan-source` → `--dialect` |
| `init` | atMostOne `--check`, `--no-agents-md`; atMostOne `--check`, `--policy`, `--no-policy`; atMostOne `--check`, `--providers`; atMostOne `--check`, `--language`; atMostOne `--check`, `--dry-run` |
| `ledger compact` | requires: `--commit` → `--plan-digest`; requires: `--plan-digest` → `--commit` |
| `migrate` | atMostOne `--revert`, `--relayed-via`; requires: `--commit` → `--plan-digest`; requires: `--plan-digest` → `--commit`; requires: `--backup` → `--revert`; requires: `--relayed-via` → `--commit`; requires: `--actor` → `--relayed-via`; requires: `--approver` → `--relayed-via`; requires: `--note` → `--relayed-via`; validator `--relayed-via`, `--as` (`USAGE`); validator `--relayed-via`, `--actor` (`USAGE`); validator `--relayed-via`, `--approver`, `--note` (`USAGE`) |
| `policy approve` | requires: `--actor` → `--relayed-via`; requires: `--relayed-via` → `--note`; validator `--relayed-via`, `--as` (`USAGE`); validator `--relayed-via`, `--actor` (`USAGE`); validator `--relayed-via`, `--approver`, `--note` (`USAGE`); validator `--approver` (`POLICY_APPROVAL_REFUSED`) |
| `purge` | requires: `--commit` → `--plan-digest`; requires: `--plan-digest` → `--commit`; validator `--before` (`USAGE`) |
| `query` | atMostOne `--plugin`, `--history`; atMostOne `--limit`, `--all`; forbids: `--kind` = `scenario`/`session`/`run`/`event`/`handoff`/`review`/`divergence`/`trajectory`/`strategy_item`/`evidence`/`subject`/`finding` → `--change` (`QUERY_INVALID_ARGUMENT`); forbids: `--kind` = `scenario`/`session`/`run`/`event`/`handoff`/`review`/`divergence`/`trajectory`/`strategy_item`/`evidence`/`finding` → `--status` (`QUERY_INVALID_ARGUMENT`); forbids: `--kind` = `change`/`task`/`scenario`/`session`/`run`/`event`/`handoff`/`review`/`divergence`/`trajectory`/`strategy_item`/`evidence`/`finding` → `--domain` (`QUERY_INVALID_ARGUMENT`); validator `--kind`, `--status` (`QUERY_INVALID_ARGUMENT`); validator `--since` (`USAGE`) |
| `retrieve` | exactlyOne `--regime`, `--domain`; requires: `--subject` → `--domain`; validator `--for-role`, `--regime` (`USAGE`) |
| `review change` | exactlyOne `--upstream-ref`, `--original-spec-ref` |
| `review scenario` | exactlyOne `--upstream-ref`, `--original-spec-ref` |
| `scenario new` | requires: `--change` → `--flow` |
| `schema` | atMostOne `--path`, `--errors`, `--error`, `--warnings`, `--warning` |
| `strategy approval-payload` | validator `--approval-at` (`USAGE`) |
| `strategy promote` | requires: `--evaluation` → `--approval`; requires: `--approval` → `--evaluation`; requires: `--signature-file` → `--approval` |
| `strategy rollback` | validator `--approval-at` (`USAGE`) |
| `tier age` | requires: `--commit` → `--plan-digest`; requires: `--plan-digest` → `--commit` |

**Paging and `--fields`** (spec 6.9, 6.10, 7.2.3, 10.9, 10.13 rules 11 and 15). A cursor is bound to the call that issued it, and `--fields` is the contract's field selection, declared in the command document and reported in `meta.fields`. The names below are deleted with no alias.

| 0.33 | 0.34 |
|---|---|
| a cursor named the command and `--kind` (`query:<kind>`; `finding list:<change>`): a changed `--since`, `--before`, `--open`, `--as-of` or `--domain` went on at the same record, silently | a cursor is bound to the command and every argument of the call that issued it except `--limit`, `--all`, `--cursor`, `--fields` and `--json` (`--all` is the unbounded `--limit` and `--json` only changes how the answer is shown, so neither binds; a cursor issued in text mode works with `--json` and the reverse). atip/1 1.1.x names only `--limit`, `--cursor` and `--fields` as exceptions; exempting `--json` and `--all` is the behaviour planned for atip/1 1.2, and no result set changes because of it. An argument equal to its default still binds: `--repo .` is not an omitted `--repo`. Another argument: exit 2, `CURSOR_INVALID`, `field` `--cursor`, `error.reason` `ARGUMENTS_CHANGED`; nothing is written. Spelling and order do not matter (`--kind=x` is `--kind x`) |
| `CURSOR_INVALID` had no reason; its message told three situations apart | `error.reason`: `FOREIGN` (not issued by this command, or not a cursor), `ARGUMENTS_CHANGED`, `EXPIRED` (issued for these arguments, but the record it points after is gone); registered under the code (`canon schema --error CURSOR_INVALID --json`) |
| a cursor of 0.33 (and of 0.29, which had its own message) continued a listing | `FOREIGN`: a cursor now carries its binding, so an older one is not one this canon issued. Start the listing again without `--cursor` |
| `--fields` was split at every comma and matched ignoring case, `_` and `-`: `changeIds`, `Reward`, `resolution_sha` | a path is the member's own key, written as it is, and the one spelling is the only one: a record's keys are snake_case, a report's own members camelCase (spec 6.3). `Reward`, `REWARD` and every other case are `USAGE` |
| `canon query --kind subject --fields changeIds` | `--fields change_ids` |
| `canon finding list --fields resolution_sha,file_ref` | `--fields resolutionSha,fileRef` |
| `canon divergence list --fields project_id,scenario_id` | drop them: `projectId` and `scenarioId` are kept in every row, so they are not selectable (`USAGE`) and need not be named |
| `canon status --fields status_version,canon_version,dangling_references` | `--fields statusVersion,canonVersion,danglingReferences` |
| `canon context --fields capability_version,join_keys` | `--fields capabilityVersion,joinKeys` |
| `--fields` took only top-level member names | the contract's path grammar: `a.b`, `a[]`, `a[].b`, and `["any.key"]` for a member whose name is not an identifier (an identifier is never bracketed). A comma inside a bracketed key does not separate paths. The paths canon declares are all top-level members, so only the dot-free spelling occurs in its answers; the grammar, the projection and the checks are `atip::fields`, held by unit tests against the contract's examples |
| `--fields` is a list option | one string option (`valueType` `string`); the list is split by the grammar. A path listed twice is kept once; an empty value, a malformed path and a path that is not declared are `USAGE`, `field` `--fields`, `expected` the selectable paths, in text mode as with `--json` (a text listing is not cut) |
| `--fields` could be given in a document (`{"fields": "id"}`), and a batch of `export` could carry it per element | `--fields` is `flagOnly` on all six commands: a `fields` key of a document is `INPUT_INVALID`, reason `FLAG_ONLY_KEY`, `field` a pointer to the key (`/fields`, `/items/1/fields`), at plan time, before any element is run. The output of a batch declares no `fields`, so `--fields` on the command line of a batch is `USAGE`, `field` `--fields`, also before any write; neither is a `BATCH_INCOMPLETE`. The fragment schemas have no `fields` property. Remove `fields` from input documents and pass `--fields` on a single call |
| `query --fields` accepted the members of the `--kind`'s schema and refused another kind's | the declared paths are the members of every kind's record (`canon schema query --json`); a member the `--kind` lacks selects nothing (it is absent from the records, as the contract says). A name no kind has is `USAGE`; its hint lists the members of this `--kind` |
| `finding list --fields summary` returned rows of `summary` alone | `round` and `seq` are always kept (`fields.keep`), as are `projectId` and `scenarioId` of `divergence list`, and `unchanged`, `waitingOn` and `nextOmitted` of `status`; a kept path cannot be selected (`USAGE`) |
| nothing in `meta` said what a projection kept | `meta.fields`: the kept paths (always-kept first, then the selected), each in its one spelling |
| a command document did not say what `--fields` takes | `outputs[].fields` `{records, paths, keep?}` on `finding list` (`/findings`), `divergence list` (`/scenarios`), `query` (`/records`), `status` and `context` (`""`: the report is the record) and on each of the three outputs of `export` (`/records`, `""`, `""`). No output has a `default`: without `--fields` the answer is the whole record and has no `meta.fields`. The paths are read off the record schema of the report, so a declaration cannot name a member the report lacks |
| a projected record had to pass a schema whose `required` was dropped by hand (`ProjectedFindingRow`, `ProjectedScenarioRow`, `ProjectedExportRecord`; the unpublished `…FieldsReport` types) | the published schema is the whole record's; the projected `data` passes it with `required` reduced to the members present in every object at or below the record (spec 6.10), which debug builds assert on every projected answer. The schemas of `finding list`, `divergence list`, `query`, `status` and `context` keep their version; the cut nodes of all six hold the contract's projectable conditions |
| `canon export --json` was one output, `ExportReport` (1.0, 1.1 on the wire): the manifest, the file written, or the preview (an `anyOf`), and its records were one of two shapes | **Decision** (contract 1.1.1 allows two ways; canon splits by shape rather than keeping a union without `fields`): three outputs, each with a `when`, its own `fields` and named by `meta.output`: `ExportReport` (the manifest; **2.0**, 2.1 on the wire: it is the manifest alone, its `records` are one shape that `--fields` cuts at `/records`, and it has no `meta` member), `ExportWrittenReport` (`--output` with `--json`; `fields.records` `""`, paths `kind`, `output`, `recordCount`) and `ExportPreviewReport` (`--dry-run`; paths `dryRun`, `kind`, `output`, `recordCount`). `--fields` is read against the output the call selects: with `--output --json` its paths are those of the written answer while the file still holds the whole manifest; in text mode (printing, or writing the file) the manifest is the output, so `--fields` cuts its records. The file `--output` writes, and the manifest of text mode, still hold the page they cover as `meta` beside the manifest |
| the report of `query` held `LedgerRecord` (`{type: object}`) | `QueryRecord`: the same object, with every member any kind declares listed as a property, so a path can be declared and checked |
| `meta.schemaVersion` of a failure without `data` was the version of the alphabetically first output of the command | the version of the first output its command document lists (`export`: `ExportReport`; `init`: `InitReport`) |
| `export`'s `when` said the manifest was the answer when neither `--output` nor `--dry-run` was given | `ExportReport` is the answer when `--dry-run` is not given and `--output` is not given or `--json` is not (in text mode the manifest goes to stdout, or to the `--output` file); `ExportWrittenReport` when `--json` and `--output` are given and `--dry-run` is not; `ExportPreviewReport` with `--dry-run`. `export --fields` help says which output it is read against |
| `query`'s `data.count` and `export`'s `data.recordCount` look like `meta.page.returned` | unchanged, and deliberate: they are report content (the records of the answer), not paging state; removing them would break consumers for no gain. The reports hold no `page`, `nextCursor`, `returned`, `hasMore` or `meta` member |

### Added
- `atip check --level L1` (31 checks over `canon schema`, arguments and data) and 28 L0 checks for a 1.1 claim; `--contract <MAJOR.MINOR>`; `data.contractVersion` and `data.prepare` in a run; the reasons `PREPARE_FAILED` and `SHOULD_FAILED` (warning).
- Fixture keys (all optional): `contractVersion`, `globalOptions`, `warnings`, `registry: "from-schema"`, `prepare`, and in `commands.<id>`: `ok`, `refused`, `missingValue`, `paged`, `fields`, `domainRejects`. A missing entry makes the checks that need it `unprovided`; a violation the run observed is still `fail`. `atip check --help` names every key.
- `L0.no-prompt` runs each `missingValue` on a pseudo-terminal; `L0.registry` compares the registry, the warning registry and the reasons with the fixture and requires every emitted code, reason and warning to be registered; `L0.refusal-effects` compares the fixture's `probe` before and after a refusal.
- `L1.validators` runs every `rejects` call without `setup`; `L1.next` follows at most 300 `meta.next` entries of read commands and says how many it left.
- `canon schema --warnings`, `--warning <CODE>`, `reasons` in registry rows, `constraints`, `domain` and `validators` in every command document, `outputs[].fields`, `meta.fields`.
- CI job `atip-l1` and `just atip` run L1 on the canon binary. canon meets L1 with one SHOULD advisory: `L1.one-meaning-values` reports that `--kind` takes disjoint value sets on `gate promote` and `purge`; both are subsets of the record-kind enum of `query` and `export`, which spec 9.6 allows.
- The contract repository's examples (tag v1.1.0, `crates/atip-check/tests/fixtures/atip-examples/`) and about 180 planted violations of the fake tool `atip-fake-tool` (now also a conforming L1 tool) are test input; each violation must fail exactly its owner.

### Changed
- canon's fixture (`crates/canon-cli/tests/atip/canon.fixture.json`) claims 1.1 and serves L0 and L1: `prepare` makes a git repository with one empty commit, `setup` creates two subjects, a change with two findings and two scenarios with a divergence each, `commands` lists `paged` and `fields`; `registry` and `warnings` are generated from `canon schema` (`CANON_BLESS_ATIP_FIXTURE=1 cargo test -p canon-cli --test atip_check` rewrites it). `atip`'s own fixture (`crates/atip-check/atip.fixture.json`) claims 1.1.
- The shared part of the schema projection is in the `atip` crate (`atip::doc`, `atip::project`, `atip::fields`); canon's tables (`effect`, `idempotency`, error codes, outputs, roles, examples) stay in `canon-cli`.
- The conformance corpus was regenerated; the new expectations are `atip-1-1-*`, the `schema` command documents and five `evidence add` refusals (they carry `field`).

### Fixed
- A refusal changes nothing (spec 8.2), `.git` included: the code tree that `gate check`, `evidence add` and the commands that bind a commit compute is built in a scratch object directory, so none of them leaves a blob or a tree in `.git/objects`; `canon trace` refuses before it writes `.canon/index`.
- Handler refusals of a declared relation, domain or validator now name the option in `field`, and `EVIDENCE_APPROVAL_INVALID` from the arguments alone answers in a directory with no repository.

### Upgrading
- Read `meta.contractVersion` (`1.1`) before the 1.1 names; ignore members and enum values you do not know.
- Look a warning code up with `canon schema --warning <CODE> --json`, not `--error`; an unknown code is `USAGE`, not `UNKNOWN_ERROR_CODE`.
- Read `error.reason` (`UNREADABLE`, `STDIN_TTY`, `EMPTY`, `NOT_JSON`, `NOT_OBJECT`, `BATCH_UNSUPPORTED`, ...) instead of `error.x-canon.reason`.
- Read `canon schema` with the new names (the first table of the `canon schema` section); `docs/cli/canon.cli.json` is `specVersion` `"2"`.
- Spell `--fields` paths as the member's own key (`change_ids` for a record, `resolutionSha` for a report), drop `--fields` from `--input` documents and from batches, and start a listing again without `--cursor` if the cursor came from 0.33 or earlier.
- Fix the calls now refused: `export --after` later than `--before`, integer options above 2^53-1.
- An `atip check` fixture written for 0.33: replace `registry` and `warnings` prose rows by names (or `"registry": "from-schema"`), add `contractVersion`, and expect `FIXTURE_INVALID` for a row with `meaning` or `fix`.

## 0.33.0 (2026-11-01)

### Breaking

canon's `--json` output and error contract now follow atip/1 L0 (https://github.com/journeyWorker/atip, spec sections 4 to 8). The old names below are deleted: there are no aliases, and every consumer in this repository (the guides the binary carries, the website in both languages, the dashboard, the dogfood evals, the conformance corpus, the command spec file) moved in the same release.

**The envelope.** `meta` holds only the members the contract defines and canon's own `x-canon`; a member with no value is absent (never `null`, never `[]`).

| 0.32 | 0.33 |
|---|---|
| `meta.canonVersion` | `meta.toolVersion`; new `meta.tool` (`canon`) and `meta.contract` (`atip/1`) on every envelope. `data.canonVersion` of `canon status` is a member of that report and stays |
| `meta.command` `"canon"` when nothing resolved | `meta.command` is absent when not even the first word resolved; the path resolved so far otherwise (`canon finding nosuch` → `finding`) |
| `meta.context.role`, `meta.context.actor` (and `null`s) | gone; `meta.context` is `{repo}` (a path relative to the working directory), present for a command that takes `--repo` |
| `meta.returned`, `meta.total`, `meta.nextCursor`, `meta.hasMore` | `meta.page` = `{returned, total, nextCursor?}`; `nextCursor` present means more follow and `meta.next` holds the same call plus `--cursor <nextCursor>` |
| `meta.unchanged: true` | `data.unchanged: true` of a write's report (a report that is a stored record, `canon subject new/adopt/move/unadopt`, or not an object: `meta.x-canon.unchanged`) |
| `meta.waitingOn`, `meta.nextOmitted` | `data.waitingOn`, `data.nextOmitted` (same rule: `meta.x-canon` for a record); `canon status` has them in `data` too |
| `meta.hotStore` of `canon subject …` | `meta.x-canon.hotStore` (the data is the stored record) |
| `meta.note` of `canon scenario new` | `data.note` |
| `meta.warnings: ["text"]` | `meta.warnings: [{"code", "message", "field"?}]`; every warning situation has a registered code (listed below) |
| `meta.next[].why` | `meta.next[].reason` |
| `meta.next[].actor`, `.role` | `meta.next[].x-canon.actor`, `.x-canon.role` |
| `meta.next[]` with `argv: []` for a command holding a `<placeholder>` | not an entry: the guidance is in the error `hint` or the report text (text mode still shows it) |
| `meta.next[].argv` without `--json` | in JSON mode every entry's `argv` carries `--json` where the command takes it |
| `meta.next: []` on a write | absent |
| `error.hint: null`, `error.suggestions: []` | absent |
| `meta.output` | new: the report's name (`BriefApproveReport`, `InitCheckReport`, `BatchFindingCloseReport`) when the command declares several outputs |
| the canon-specific envelope schemas (`envelopes` of `docs/cli/canon.cli.json`) | removed; the contract's `envelope.schema.json`, `error.schema.json` and `registry-entry.schema.json` are vendored unchanged in `crates/atip/schema/` and pinned by digest; `docs/cli/canon.cli.json` has `"contract": "atip/1"` |

Every report of a command that writes, and `canon status`, gained the optional members `unchanged`, `waitingOn` and `nextOmitted`, so their `schemaVersion` is `1.1` (`BatchReport` too, which also reports `unchanged` when every element did). `canon scenario new` also gained `data.note`.

**Wrong calls.** `--json` is accepted anywhere before `--`, at the root and on groups too (`canon --json`, `canon finding --json`).

| Call | 0.32 | 0.33 |
|---|---|---|
| an unknown command | `USAGE` (clap's text in text mode) | `UNKNOWN_COMMAND`, `field` `command`, `expected` the valid words, `received`, `suggestions` |
| no command (`canon`, `canon finding`, `canon brief`, `canon report`) | `USAGE` | `COMMAND_REQUIRED`, `expected` the commands of that level (for `brief` and `report` the 0.28 removed-spelling message is the hint) |
| an unknown option, a missing value, a bad `--fields` name | `USAGE`, or `UNKNOWN_FIELD` for `--fields` | `USAGE`, `field` the argument; a bad `--fields` name lists the selectable fields in `expected` |
| a bug (panic) | exit 101 | `INTERNAL`, exit 1, the message says how to report it; a closed stdout still ends the process by SIGPIPE (a signal exit, outside the registry) |

In text mode every refusal leaves stdout empty and opens stderr with `canon: <CODE>: <message>`, then indented `field:`, `expected:`, `suggestions:` and `hint:` lines (it was `canon <command path>: <CODE> — <message>` and `hint: …`). A failure that carries a human report (exit 1: `canon gate check` red, `canon brief check` with blockers) still prints that report on stdout and no error line, since the report is the answer; the contract's 7.4.1 form is RECOMMENDED, not required.

**Error codes.** The old names are deleted.

| 0.32 | 0.33 | exit |
|---|---|---|
| `PLAN_CHANGED` | `PLAN_STALE` | 2 |
| `INPUT_ELEMENT_FAILED` | `BATCH_INCOMPLETE` (data shape and pointers unchanged; a crashed element's own error is `INTERNAL`) | 1 |
| `INPUT_BATCH_UNSUPPORTED`, `INPUT_INVALID_TYPE`, `INPUT_UNKNOWN_FIELD`, `INPUT_UNREADABLE`, `INPUT_STDIN_TTY` | `INPUT_INVALID`. A fault in the value of `--input` itself has `field` `--input` and `error.x-canon.reason`: `unreadable`, `tty`, `empty`, `syntax` or `batch-unsupported` (the contract's one code cannot say which; splitting the code is an atip/2 candidate). A fault in the document against its fragment schema has a JSON pointer `field` and no reason | 2 |
| `INPUT_STDIN_CONFLICT` | `USAGE`, `field` `--input` | 2 |
| `--input` given twice or without a value (was `INPUT_INVALID`) | `USAGE`, `field` `--input` | 2 |
| `INPUT_INVALID`, `INPUT_CONFLICT`, `INPUT_TOO_LARGE` | unchanged | 2 |
| `INVALID_CURSOR` | `CURSOR_INVALID` (`field` `--cursor`) | 2 |
| `UNKNOWN_FIELD` | `USAGE`, `field` `--fields` | 2 |
| `USAGE` for an unknown command / no command | `UNKNOWN_COMMAND` / `COMMAND_REQUIRED` | 2 |
| (none) | `INTERNAL` | 1 |
| `ADAPTER_REFUSED` used with exit 1 and 2 | `ADAPTER_REFUSED` (2); `ADAPTER_RESPONSE_INVALID` (1) for `canon adapter validate` on an envelope that breaks a rule | 2 / 1 |
| `EVIDENCE_BATCH_REFUSED` used with exit 2 and 1 | `EVIDENCE_BATCH_REFUSED` only for a refused promotion (1); an unwritable directory is `WRITE_UNAVAILABLE` (2), a store problem `EVIDENCE_STORE_UNAVAILABLE` (2) or `EVIDENCE_STORE_FAILED` (1), a write failing after the first record `WRITE_FAILED` (1) | 1 / 2 |

**Exit codes** now come from the code's registry row alone (`canon schema --errors --json`); nothing sets an exit at a call site, and only 0, 1 and 2 exist (signal exits 128+n are outside the registry). Exit 1: the command ran and its answer is negative or incomplete; exit 2: it refused to run. `canon subject move` blocked by a gate violation, `canon brief approve` and `canon evidence add` batches, `canon adapter` and the batch runner no longer compute an exit. `POLICY_APPROVAL_UNREADABLE` is exit 1 (it was registered 2 but `subject move` returned 1). `BRIEF_UNREADABLE` read during `canon brief approve`'s check is exit 2 (it was 1).

`WRITE_FAILED` is exit 1 (a write that began and failed). The same failure known before the first write (a target that cannot be written) is the new `WRITE_UNAVAILABLE`, exit 2, with nothing changed, and the message names the path. Every command that writes checks it up front (the helper is `write_mode.rs`): `subject new/move/adopt/unadopt`, `change new`, `feature new`, `scenario new`, `inventory sync`, `ingest plans/sessions/records`, `report build/snapshot`, `dispatch begin/end`, `context-pack add`, `prompt add`, `plugin sync`, `gate promote`, `gate install-hooks`, `divergence add/accept/defer/resolve`, `ledger compact`, `tier age`, `purge`, `export`, `strategy promote/rollback`, `artifacts store/move`, `skills install`, `evidence add`/`audit`, `finding add/close`, `review`, `task done`, `init`, `demo init/review`, `migrate`, `brief approve` and `policy approve`. A store with its own precondition code keeps it (`ARTIFACTS_STORE_UNREACHABLE`, `EVIDENCE_STORE_UNAVAILABLE`). `ingest plans` now refuses on a read-only repo even when it would have written nothing, because opening its store creates `hot.db`. `canon retrieve` scoped by neither or both of `--regime` and `--domain` (and a `--for-role` that disagrees with `--regime`) is `USAGE` with `field` now; `RETRIEVE_FAILED` stays for a regime key that cannot be derived.

The thirteen exit-2 codes named for a failure during the work (and `WRITE_FAILED`, the fourteenth row), decided one by one (a: the same failure can happen before and during the work, so the code is split; b: only before, stays exit 2; c: only during, becomes exit 1):

| Code | Decision | Split into | Exit |
|---|---|---|---|
| `ARTIFACTS_STORE_FAILED` | a | `ARTIFACTS_STORE_UNREACHABLE` (2) before, `ARTIFACTS_STORE_FAILED` (1, retryable) during | 2 → 1 |
| `ARTIFACTS_STORE_UNREACHABLE` | a | stays for the store that cannot be attached or reached before the work; mid-upload is `ARTIFACTS_STORE_FAILED` | 2 |
| `EVIDENCE_STORE_FAILED` | a | `EVIDENCE_STORE_UNAVAILABLE` (2, retryable) before, `EVIDENCE_STORE_FAILED` (1) during | 2 → 1 |
| `HOOKS_INSTALL_FAILED` | a | `HOOKS_INSTALL_REFUSED` (2) before, `HOOKS_INSTALL_FAILED` (1) during | 2 → 1 |
| `INIT_SKILL_INSTALL_FAILED` | c | raised only after `canon.yaml` was written | 2 → 1 |
| `INVENTORY_FAILED` | a | `INVENTORY_REFUSED` (2) for configuration and lock problems, `INVENTORY_FAILED` (1) for store errors while syncing | 2 → 1 |
| `LEDGER_ARCHIVE_UNAVAILABLE` | b | an up-front check that the ledger root is named `ledger` | 2 |
| `MIGRATE_PINS_FAILED` | c | raised only after files moved and the index was rebuilt | 2 → 1 |
| `PLUGIN_SYNC_FAILED` | b | every error of the run is a resolution error; write errors are `PLUGIN_SYNC_ERRORS` (1) | 2 |
| `POLICY_APPROVAL_FAILED` | a | `POLICY_APPROVAL_REFUSED` (2) before, `POLICY_APPROVAL_FAILED` (1) when writing the approval file | 2 → 1 |
| `RETENTION_EXPORT_FAILED` | a | `RETENTION_EXPORT_REFUSED` (2) before, `RETENTION_EXPORT_FAILED` (1) during | 2 → 1 |
| `RETENTION_PURGE_FAILED` | a | `RETENTION_PURGE_REFUSED` (2) before, `RETENTION_PURGE_FAILED` (1) once `--commit` is deleting | 2 → 1 |
| `RETRIEVE_FAILED` | b | only usage and derivation errors; a store outage still degrades to empty guidance and exit 0 | 2 |
| `WRITE_FAILED` | a | `WRITE_UNAVAILABLE` (2) before, `WRITE_FAILED` (1) during | 2 → 1 |

`MIGRATE_STOPPED` and `CHANGE_ADOPTION_INCOMPLETE` describe work that began, so they are exit 1 now (they were 2): a caller that sees exit 2 may assume nothing changed. A failure between the two records of `canon subject adopt` / `unadopt` is `CHANGE_ADOPTION_INCOMPLETE` (it was `SUBJECT_ADOPT_REFUSED`, exit 2).

**Warning codes.** New, registered with `exit` 1 or 2 and `retryable` false like error codes: `BRIEF_ADOPTION_UNAPPROVED`, `BRIEF_DRAFT_PENDING`, `BRIEF_OVERRIDE_ON_RECORD`, `BRIEF_UNAPPROVED_NOT_ENFORCED`, `DASHBOARD_SNAPSHOT_UNAVAILABLE`, `DISPATCH_DIFF_RECORDS_UNAVAILABLE`, `DISPATCH_RUN_COPIES_DIVERGE`, `DISPATCH_TIER_NOT_PERSISTED`, `LEDGER_KIND_ROUTED_AWAY`, `LEDGER_NO_SCENARIOS`, `LEDGER_RECORDS_UNREADABLE`, `LEDGER_ROLLBACK_NOT_RESTORED`, `LEDGER_UNREADABLE`, `LEGACY_GUIDE_STALE`, `LEGACY_STATE_FOUND`, `OLD_BRIEF_FORMAT_FOUND`, `OLD_LAYOUT_FOUND`, `OVERRIDE_REASON_UNUSED`, `OVERRIDE_RECORDED`, `OVERRIDE_REFUSAL_WAIVED`, `POLICY_MISSING`, `POLICY_NOT_APPROVED`, `POLICY_SPEC_COVERAGE_ABSENT`, `POLICY_SPEC_COVERAGE_INVALID`, `POLICY_UNREADABLE`, `QUERY_PLUGIN_DIAGNOSTIC`, `REFERENCES_UNCHECKED`, `REPORT_TIER_NOT_READ_DIRECTLY`, `RETRIEVE_REGIME_FELL_BACK`, `REVIEW_RECORDS_UNMIGRATED`, `ROLE_UNKNOWN_RECORDED`, `SCENARIO_INDEX_CHECK_FAILED`, `SCENARIO_INDEX_NOT_REFRESHED`, `SCENARIO_INDEX_REFRESHED`, `SCENARIO_SUBJECT_UNKNOWN`, `SEARCH_GITIGNORE_MISSING`, `SEARCH_INDEX_IN_MEMORY`, `SEARCH_INDEX_REBUILT`, `STRATEGY_DEMOTED`, `SUBJECT_OVERRIDE_ON_RECORD`, `SUBJECT_REOPENED`, `TASK_PROOF_IS_CANON_COMMAND`, `TASK_REIMPORT_INCOMPLETE`, `TASK_STATUS_NOT_REFRESHED`, `UNKNOWN_ROLE_IGNORED`, plus the existing `CONFIG_MISSING`, `CONFIG_UNREADABLE`, `DISPATCH_MANIFEST_MISMATCH`, `DISPATCH_MANIFEST_UNREADABLE`, `LAYOUT_MIGRATION_REQUIRED`, `POLICY_APPROVAL_UNREADABLE` and `POLICY_CHANGED_SINCE_APPROVAL` where the same situation was a warning.

**Consumers.** The npm launcher exits 128+n when the binary dies by a signal (it was 1, which canon now uses for a ran-and-found answer). The dashboard reads an absent `error.hint`. The embedded guides, the website (English and Korean), the dogfood evals and `crates/canon-cli/tests/old_names.rs` carry the new names; the conformance corpus was regenerated and differs only by the contract changes above.

### Added
- `atip check --bin <binary> --level L0 --fixture <file> [--json]`, a new workspace crate `atip-check` with the binary `atip`: it runs a built binary and checks the atip/1 L0 contract from outside (argv in; stdout, stderr, exit status and the files it changes out). It runs 19 L0 checks (15 MUST, 4 SHOULD): the 16 of the contract repository's `approaches/checker.md` and `L0.refusal-effects`, `L0.next` and `L0.page`. Each pass condition belongs to exactly one check, so breaking one rule fails one check. Each invocation runs in its own fresh copy of the fixture state with an environment of only `PATH`, `HOME`, `LANG=C.UTF-8` and the fixture's variables, and every check reports `pass`, `fail`, `unprovided`, `unsupported` (does not apply) or `entailed`. A violation seen is a `fail` even when the fixture lacks the entry; `unprovided` is only for a check that saw nothing wrong and lacked `probe` or `registry`. Every MUST check passing exits 0; a failed level exits 1 with `LEVEL_NOT_MET` and the check list in `data`; a refusal exits 2 (`USAGE`, `BINARY_UNUSABLE`, `FIXTURE_INVALID`, `LEVEL_UNSUPPORTED`) and writes nothing. `--level L1` and `L2` are refused with `LEVEL_UNSUPPORTED` until 0.34 and 0.35. A refusal (exit 2) that changes the working directory or `HOME` fails `L0.refusal-effects` and names the paths. A registry the tool prints with `schema --errors --json` is compared with the fixture's. A probe that waits for input on a terminal fails `L0.no-env-switch`. Output on stderr that carries no error or result is reported as a recommendation, not a failure; a signal exit counts in both forms (wait status, 128+n). `atip` follows the contract at L0 itself, ends by SIGPIPE on a closed stdout, and passes `atip check` on itself.
- The checker's tests plant one violation per pass condition (about fifty) in a fake tool (`atip-fake-tool`, behaviour set by a JSON configuration; a test-only binary behind the `test-support` feature, not built by `cargo build -p atip-check` or installed by `cargo install`) and require that the condition's owner, and no other check, fails; the same run with the condition switched off must not fail. The examples of the contract repository, pinned at commit `365244c`, are test input (`crates/atip-check/tests/fixtures/atip-examples/TABLE.md`).
- CI job `atip-l0` and `just atip` run `atip check` at L0 on the canon binary and on `atip`. canon's fixture is `crates/canon-cli/tests/atip/canon.fixture.json`; its `registry` is generated from `canon schema --errors --json` and a test fails when the committed file differs (`CANON_BLESS_ATIP_FIXTURE=1 cargo test -p canon-cli --test atip_check` rewrites it).

### Changed
- The error value (`CliError` and its builder), `redact`, the error-code row type, JSON-mode detection, the one-line envelope output and the shell quoting and splitting of next-step commands moved into a new workspace crate, `atip`, that depends on no canon crate. Output, exit codes and the command spec file are byte-identical to 0.32.0.

## 0.32.0 (2026-10-31)

An agent can record the approval a human gave in the conversation, and release notes move from the README to this file.

### Added
- `canon brief show <change> --body` prints the brief as written, then a `digest: sha256:…` line equal to the digest `canon brief approve` records. `--json` gives `body` and `digest`.
- `--relayed-via <tool>` on `canon brief approve`, `canon policy approve`, `canon divergence accept` and `canon migrate --commit`: an agent role records the human's answer from the conversation (`--approver`, `--note` with the human's words, `--actor` or `CANON_ACTOR`). `brief approve` with `--relayed-via` also needs `--digest <change>=<sha256:…>` per brief, the digest the human was shown; a brief that changed since is refused with `RELAY_DIGEST_MISMATCH` (exit 2, nothing written).
- Relayed approvals are marked: the `Approved:` line reads `(relayed by <role> <actor> via <tool>)`, and `policy.approval.json`, divergence acceptance records and the migrate journal gain a `relay` field. `canon brief show`, `canon status` (`relay` in each brief entry) and the dashboard briefs page show it.
- `approval: { relay: allow | deny }` in `canon.yaml`, default `allow`. With `deny`, a relayed call is refused with `HUMAN_ONLY` naming the key. `canon init` writes the key as a comment.

### Changed
- `canon brief approve`, `canon policy approve` and `canon migrate` accept `--actor`; `canon divergence accept` and `canon migrate` accept `--approver` and `--note`.
- An agent role calling one of the four commands without `--relayed-via` still gets `HUMAN_ONLY`; the hint now describes showing the brief, asking, and recording with `--relayed-via`. The skill guides and `canon status` next steps describe the same procedure instead of "report the command and wait".
- Release notes live in `CHANGELOG.md`; the README keeps the introduction and quick start. Contributors run `just` to list the build, test, lint and gate recipes.

## 0.31.0 (2026-10-28)

Id options lose their `-id` suffix, briefs become plain frontmatter documents, and `canon search` / `canon trace` are new.

### Breaking
- The 14 id options lose `-id` on every command (`--actor-id` → `--actor`, `--change-id` → `--change`; `--repo` stays). Old spellings have no alias and fail with `USAGE` (exit 2).
- `--input` document keys follow the option names (`scenarioId` → `scenario`); old keys fail with `INPUT_UNKNOWN_FIELD` (exit 2). Record, report, error and `--fields` keys keep `*_id` / `*Id`.
- `canon status --json` `statusVersion` is `4`: a subject's `brief` object is replaced by `briefs`, a list with one entry per change the subject answers for.
- A brief is frontmatter, a title, `##` sections (exact English headings) and the `Approved:` line, with no HTML comments; waivers are the frontmatter `waive` list and a chore has `kind: chore`.
- A 0.30 brief gets blocker `brief.old-format`; `evidence add`, `subject move` to ship or reopen, `subject adopt` and `review change` refuse it with `OLD_BRIEF_FORMAT` until `canon migrate`.
- Not-found and invalid input now exit 2; exit 1 stays for check results and refused verdicts. `canon adapter authorize` exits 2 (`ADAPTER_REFUSED`) for a broken envelope or policy file (was 1).

### Added
- `canon search "<text>"` finds records, brief sections, flow steps and scenario text, with neighbors; options `--kind`, `--expand <N>`, `--limit <N>`. No match is exit 0; empty text is exit 2.
- `canon trace <finding key|review id|sha>` prints one review loop in time order, including archived versions. An unknown or invalid operand is exit 2.
- `canon brief approve` takes several change ids; if any is refused the call fails with `BRIEF_APPROVE_REFUSED` (exit 2) and writes nothing. The dashboard briefs page can approve several too.
- `canon migrate` also rewrites 0.30 briefs (`--commit --plan-digest`); a commit that re-binds approvals is human-only (`HUMAN_ONLY` for agent roles).
- A brief with invalid frontmatter is a blocker (`brief.frontmatter-invalid`); `canon context-pack show` / `verify` accept only `sha256:` plus 64 lower-case hex digits.

### Changed
- A subject answers for every adopted change that is tagged, approved or a chore, whatever the adoption order; an unapproved chore blocks reopen and ship. An untagged, never-approved change is only a draft.
- `canon demo init` refuses a directory holding `canon.yaml` (`INIT_CONFIG_EXISTS`); `canon gate install-hooks` refuses a `--repo` that is not a directory (`HOOKS_INSTALL_FAILED`).
- `canon search` / `canon trace` keep a derived index in `.canon/index/`, which `canon init` adds to `.gitignore`; deleting it loses nothing.

### Fixed
- Commands without `--repo` (`canon schema`, `canon skills show`) no longer fail with `CONFIG_MISSING` outside a repo in release builds.
- `canon migrate --revert` refuses when a file the migrate left was deleted since.

### Upgrading
1. Run `canon migrate` on a repo with 0.30 briefs, then have the human run `canon migrate --commit --plan-digest <digest from the preview>`; `canon migrate --revert` undoes it.
2. Rewrite old option spellings in scripts and CI using the table below, and rename `--input` document keys the same way.

<!-- canon:generated removed-031 begin -->
| 0.30 spelling | 0.31 spelling | What changed |
|---|---|---|
| `--actor-id` on `canon runs create`, `canon divergences accept`, `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon evidence add`, `canon evidence audit`, `canon features create`, `canon findings create`, `canon findings close`, `canon reviews change`, `canon reviews scenario`, `canon scenarios create`, `canon strategies rollback`, `canon subjects move`, `canon subjects create` | `--actor` |  |
| `--session-id` on `canon runs create`, `canon divergences accept`, `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon evidence add`, `canon evidence audit`, `canon features create`, `canon findings create`, `canon findings close`, `canon reviews change`, `canon reviews scenario`, `canon scenarios create`, `canon subjects move`, `canon subjects create` | `--session` |  |
| `--project-id` on `canon divergences accept`, `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon evidence add`, `canon evidence approval-payload`, `canon evidence audit`, `canon features create`, `canon reviews change`, `canon reviews scenario`, `canon scenarios create` | `--project` |  |
| `--change-id` on `canon findings create`, `canon findings list`, `canon query`, `canon scenarios create`, `canon subjects adopt`, `canon subjects unadopt` | `--change` |  |
| `--run-id` on `canon evidence add`, `canon evidence approval-payload`, `canon evidence audit`, `canon ingest-records` | `--run` |  |
| `--task-id` on `canon runs create`, `canon evidence add`, `canon evidence approval-payload` | `--task` |  |
| `--subject-id` on `canon changes create`, `canon retrieve`, `canon scenarios create` | `--subject` |  |
| `--scenario-id` on `canon evidence add`, `canon evidence approval-payload`, `canon findings create` | `--scenario` |  |
| `--skill-id` on `canon runs create` | `--skill` |  |
| `--parent-run-id` on `canon runs create` | `--parent-run` |  |
| `--evaluator-id` on `canon evidence audit` | `--evaluator` |  |
| `--review-id` on `canon findings create` | `--review` |  |
| `--plugin-id` on `canon query` | `--plugin` |  |
| `--contradicting-trajectory-id` on `canon strategies rollback` | `--contradicting-trajectory` |  |
<!-- canon:generated removed-031 end -->

3. Tools that read `canon status --json` must read `briefs` instead of `brief` (`statusVersion` 4).

## 0.30.0 (2026-10-27)

Stored records get one naming rule and `evidence_record` becomes `evidence`; `canon migrate` moves a 0.29 repo over.

### Breaking
- Every store names a record `kind=<kind>/<key>_<digest8>.json`, and the `area=` level is gone from ledger paths; the same key with different content is refused.
- The kind `evidence_record` is now `evidence` on disk, in the `kind` field, the schema, `canon.yaml` `routing:` and aging keys, and report views.
- A 0.29 repo warns on read commands and refuses writes until `canon migrate`; 0.29 query cursors are rejected.
- A new blocker or should-fix finding needs `--introduced-rev <rev>` or `--introduced-unknown`.

### Added
- `canon migrate` previews the plan and digest; `--commit --plan-digest <digest>` applies it with a backup under `.canon/migrate-backup/`; `--revert` undoes the last migrate.
- `canon finding add --review-id <id>` links a finding to its review (`--review` from 0.31); each review run gets one review id.
- `canon query` marks dangling references, and `canon status --json` counts them in `danglingReferences`.

### Upgrading
1. Run `canon migrate`, review the plan, then `canon migrate --commit --plan-digest <digest from the preview>`.
2. Restart any paged `canon query` from the first page.

## 0.29.0 (2026-10-25)

`canon gate check`, `canon status` and batch `canon evidence add` run much faster on large repos, with identical output.

## 0.28.0 (2026-10-24)

One grammar for the whole CLI, generated from one command spec. Old spellings fail with exit `2` and an `error.hint` naming the replacement; no deprecated aliases.

### Breaking
- Every group needs a subcommand; the primary object is the operand: `canon brief show`, `canon task done add-login#1`, `canon prompt add reviewer@v1`; mode flags became commands.
- One meaning per option: `--kind` record kind, `--role` attributed role, `--actor-id` who acts, `--approver` approving human, `--limit` pages, `--out` → `--output`.
- `--rev <REV>` replaces `--pin`, `--sha`, `--artifact-sha`, `--reviewed-sha`; `--resolution-rev` and `--introduced-rev` replace `--resolution-sha` and `--introduced-by`.
- `--json` prints one envelope and nothing on stderr: `{"ok", "data", "meta"}` or `{"ok": false, "error", "meta"}`; warnings in `meta.warnings`; every report, error and `--input` key is camelCase (`foo_bar` → `fooBar`), except `canon context`'s `policy.*` keys (snake_case, as in `policy.yaml`); the `export` result key `out` is `output`.
- `purge`, `tier age`, `ledger compact`, `artifacts move` and `migrate` preview by default; `--commit --plan-digest <DIGEST>` acts (`PLAN_CHANGED` if the plan moved); their `--dry-run` is removed.
- `brief approve`, `policy approve`, `divergence accept` are human-only (`HUMAN_ONLY`); `brief approve` with blockers fails `BRIEF_APPROVE_REFUSED` (exit `2`); `brief check` with blockers exits `1`.
- Error codes renamed: `ARTIFACTS_MIGRATE_REFUSED` → `ARTIFACTS_MOVE_REFUSED`, `EVIDENCE_VAULT_FAILED` → `ARTIFACTS_STORE_FAILED`, `FINDING_RESOLUTION_SHA_UNEXPECTED` → `FINDING_RESOLUTION_REV_UNEXPECTED`.
- Error codes removed: `PURGE_PLAN_REQUIRED`, `FINDING_RESOLUTION_SHA_REQUIRED`, `FINDING_UNRESOLVABLE_COMMIT` (an unknown revision is `NO_COMMIT`).
- Exit changes: every `*_NOT_FOUND`, `*_UNREADABLE` and `*_INVALID_ARGUMENT` exits `2`, as do `init --check` of a malformed config and `task done` on an unknown task.
- `canon context` keys record kinds by the name `--kind` takes (`evidence`, not `evidence_record`); `finding close` reports a repeat with `meta.unchanged: true` instead of a report `unchanged` key.
- `--project-id` only with more than one spec root; `schema --all` is gone (use `--as <role>`); `skills install` writes a short `SKILL.md` stub; an empty check reports `UNVERIFIABLE` (exit `1`).

### Added
- `--input` on write commands takes arguments as JSON: `--input '{"operands": ["auth.login.01"]}'`, `--input file.json` or `--input -`; keys are camelCase option names plus `operands`.
- `canon skills show <NAME> [--full]` prints the embedded guide; `canon schema <command> --json` shows effect, roles, exits, errors; `schema --errors --json` lists every error code.
- `canon context` gains a `commands` index (filtered by `--as`); `--fields` takes camelCase or snake_case, an unknown name is `UNKNOWN_FIELD` (exit `2`).
- `--repo <DIR>` is declared once for all commands (default: nearest `canon.yaml`); `--session-id` joins `--actor-id`; `--override-reason` is the only "proceed although refused" flag.
- `canon subject move --to` changes a subject's state (`subject show` replaces `subject status`); `evidence add --all-scenarios --report junit:a.xml` is the batch form.
- Uncommitted code is recorded, not refused: records carry a `code_tree` and `worktree_dirty`, and `canon.yaml` `code.exclude` (default `docs/**`, `*.md`) says what is not code.
- Destructive commands report `planDigest`, `effects[]`, `committed`; commands needing a commit refuse with `NO_COMMIT`; `canon migrate` rewrites hooks, old skill and `AGENTS.md`, reports `backupDir`.

### Changed
- Repeating an identical write is a no-op with `meta.unchanged` (exit `0`); `divergence accept` defaults `--role` to `reviewer`; `init --check` with a failing section exits `1`.

### Removed
- `canon gate task` (use `canon task done`), the `canon fmt` alias, `scenario new --from`, `review add --scenario-ids-from`, and the other spellings in the table below.

### Upgrading
1. Run `canon migrate`, then `canon migrate --commit --plan-digest <DIGEST>` (`meta.next[0].argv` has it with `--json`); backups go to `.canon/migrate-backup/<timestamp>/`.
2. Refresh the skill stub: `canon skills install`.
3. Rewrite old spellings in your scripts using the table below.

<!-- canon:generated removed begin -->
| 0.27 spelling | 0.28 spelling | What changed |
|---|---|---|
| `canon brief` (bare) | `canon briefs get` | a group is never runnable; the change is the operand |
| `canon context-pack new` | `canon context-packs create --manifest` |  |
| `canon demo add` | `canon demo-review` |  |
| `canon divergence promote` | `canon gate promote --kind divergence` |  |
| `canon divergence status` | `canon divergences list` |  |
| `canon evidence vault` | `canon artifacts store` |  |
| `canon fmt` | `canon format` | the `fmt` alias is gone; the directory is an optional operand |
| `canon gate selftest` | `canon selftest --suite trust-spine-gate` |  |
| `canon gate task` | `canon tasks done` | the task id is the operand; installed hooks are rewritten by `canon migrate` |
| `canon ingest artifacts` | `canon ingest-records` | "artifact" now means the blob store only |
| `canon learn promote` | `canon strategies promote` | the strategy id is the operand |
| `canon learn approve` | `canon strategies approval-payload --evaluation --approver --approval-at` | the strategy id is the operand; `approve` is reserved for commands that record a human approval |
| `canon learn rollback` | `canon strategies rollback` | the strategy id is the operand |
| `canon regime-key` | `canon regime-show --role-segment --repo-name --area --hash` |  |
| `canon report` (bare) | `canon report build` | `report check` and `report snapshot` are the other two modes |
| `canon review add` | `canon reviews scenario` | split by what it reviews: `review change` reviews a chore change |
| `canon subject status` | `canon subjects get` | `subject move --to` changes the state |
| `--check` on `canon report` | `canon report check` |  |
| `--snapshot` on `canon report` | `canon report snapshot` | the output directory is the operand |
| `--check` on `canon format` | `canon format` | `format` always validates; drop the flag |
| `--check-config` on `canon init` | `canon init-check` |  |
| `--change-id` on `canon briefs get`, `canon briefs check`, `canon briefs approve` | `canon briefs get` | the change is the operand |
| `--change` on `canon briefs get`, `canon briefs check`, `canon briefs approve` | `canon briefs get` | the change is the operand |
| `--change-id` on `canon findings close` | `canon findings close` | the change is the operand |
| `--run-id` on `canon runs end` | `canon runs end` | the run is the operand |
| `--subject-id` on `canon subjects adopt`, `canon subjects unadopt` | `canon subjects adopt` | the subject is the operand and the change is `--change` |
| `--name` on `canon prompts create`, `canon prompts get` | `canon prompts create` | name and version are one operand, name@version |
| `--version` on `canon prompts create`, `canon prompts get` | `canon prompts create` | name and version are one operand, name@version |
| `--scenario-id` on `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon divergences accept` | `canon divergences add` | the scenario is the operand |
| `--scenario-id` on `canon reviews scenario` | `canon reviews scenario` | the scenarios are operands |
| `--scenario-ids-from` on `canon reviews scenario` | `--input` | a batch is an `--input` array |
| `--change-id` on `canon reviews scenario` | `canon reviews change` | a chore change is reviewed with `review change` |
| `--scenario-id` on `canon reviews change` | `canon reviews scenario` | scenarios are reviewed with `review scenario` |
| `--scenario-ids-from` on `canon reviews change` | `canon reviews scenario` | scenarios are reviewed with `review scenario` |
| `--change-id` on `canon reviews change` | `canon reviews change` | the change is the operand |
| `--from` on `canon scenarios create` | `--input` | a batch is an `--input` array with an `id` per element |
| `--all` on `canon schema` | `canon schema` | the listing is unfiltered; `--as` filters it by role |
| `--agent-id` on `canon runs create` | `--actor` |  |
| `--reviewer` on `canon divergences add`, `canon divergences defer`, `canon divergences resolve`, `canon divergences accept`, `canon findings create`, `canon reviews scenario`, `canon reviews change` | `--actor` | it is the reviewer, and required where `--reviewer` was |
| `--by` on `canon briefs approve`, `canon policy approve` | `--approver` |  |
| `--principal` on `canon strategies approval-payload` | `--approver` |  |
| `--approval-by` on `canon evidence add`, `canon evidence approval-payload` | `--approver` |  |
| `--approved-at` on `canon strategies rollback` | `--approval-at` |  |
| `--signature` on `canon strategies promote` | `--signature-file` |  |
| `--approval-signature-file` on `canon evidence add` | `--signature-file` |  |
| `--context-manifest` on `canon runs create` | `--manifest` |  |
| `--sha` on `canon divergences add`, `canon divergences defer`, `canon divergences resolve` | `--rev` | the commit the record is about; default HEAD |
| `--pin` on `canon reviews scenario`, `canon reviews change` | `--rev` | default HEAD |
| `--artifact-sha` on `canon evidence add`, `canon evidence audit`, `canon evidence approval-payload` | `--rev` | default HEAD |
| `--reviewed-sha` on `canon findings create` | `--rev` | default HEAD |
| `--resolution-sha` on `canon findings create`, `canon findings close` | `--resolution-rev` | default HEAD when fixed |
| `--introduced-by` on `canon findings create` | `--introduced-rev` | no default |
| `--out` on `canon export` | `--output` |  |
| `-k` on `canon retrieve` | `--top` |  |
| `--k` on `canon retrieve` | `--top` |  |
| `--role` on `canon retrieve` | `--for-role` | `--role` means only attribution |
| `--kind` on `canon evidence add` | `--class` | an external re-audit is `evidence audit`, not `--class audit` |
| `--kind` on `canon changes create` | `--change-kind` | `--kind` is reserved for record kinds |
| `--status` on `canon runs end` | `--run-outcome` |  |
| `--status` on `canon divergences add` | `--state` |  |
| `--outcome` on `canon reviews scenario`, `canon reviews change` | `--review-outcome` |  |
| `--source` on `canon skills-install`, `canon skills-check`, `canon skills-doctor` | `--skills-source` |  |
| `--source` on `canon ingest-plans` | `--plan-source` |  |
| `--role` on `canon regime-show` | `--role-segment` |  |
| `--repo` on `canon regime-show` | `--repo-name` | the repo segment of the key; `--repo` names a directory on other commands |
| `--target` on `canon skills-install`, `canon skills-check`, `canon skills-doctor` | `--repo` | the repo is `--repo` on every command; omit it to use the nearest directory holding canon.yaml |
| `--canon-yaml` on `canon query` | `--repo` | the repo's canon.yaml is found from `--repo`, or from the nearest directory holding one when it is omitted |
| `--dry-run` on `canon ledger compact`, `canon migrate`, `canon purge` | `--commit --plan-digest` | the bare run previews; `--commit --plan-digest` acts |
| `--plan` on `canon purge` | `canon purge` | the bare run previews; `--commit --plan-digest` acts |
| `--confirm` on `canon purge` | `--commit --plan-digest` | the bare run previews; `--commit --plan-digest` acts |
| `--evaluator-id` on `canon evidence add` | `canon evidence audit` | an external evaluator's re-audit is its own command |
| `--evaluator-version` on `canon evidence add` | `canon evidence audit` | an external evaluator's re-audit is its own command |
| `--evaluator-digest` on `canon evidence add` | `canon evidence audit` | an external evaluator's re-audit is its own command |
| `--audit-result` on `canon evidence add` | `canon evidence audit` | an external evaluator's re-audit is its own command |
<!-- canon:generated removed end -->

4. Scripts reading `--json`: read `data`, use camelCase keys, treat exit `1` (finding) and `2` (refused) differently.
5. Use `--rev` (default `HEAD`) instead of `--pin`/`--sha`; use the bare preview then `--commit --plan-digest` instead of `purge --confirm`/`--dry-run`.

## 0.27.0 (2026-10-22)

Two safety fixes: a gate can no longer pass without canon state, and read commands no longer write.

### Breaking
- A command that needs canon state and finds none refuses with `CONFIG_MISSING` (exit `2`); before, `canon gate check` without `canon.yaml` printed `clean` and exited `0`.

### Fixed
- Commands that `canon schema` marks `effect: read` leave the tree unchanged (`status`, `gate check`, `report --check` and `query` reads no longer write).
- `query` fails with an unavailable-tier error when the hot path is a directory or not a SQLite file; `format` refuses a corpus root that is not a directory.

## 0.26.0 (2026-10-22)

`brief check` now reads a brief in the language it is written in, judges Intent and Questions, and adds six advisory prose rules.

### Added
- `brief check` detects the brief's language from its prose (`ko`, `en`; `ja` and `zh` get structure rules only); JSON gains `languageSource` and `languageNote`.
- Six advisory prose rules (`prose.code-citation`, `.parenthetical`, `.decision-history`, `.ai-vocabulary`, `.ko-ending`, `.length`), waivable in frontmatter; they never block `brief approve`.
- A brief with advisories but no blockers gets a polish step (`reference/brief-polish.md`, then `canon brief check`) in `canon status` and `meta.next` before the human step.
- The briefs page shows advisory totals, a per-brief badge, language, and findings grouped by rule.
- A `--project-id` naming no spec root in `canon.yaml` is refused with `UNKNOWN_SPEC_ROOT` (exit `2`) before anything is written.

### Changed
- `language:` in `canon.yaml` now overrides detection instead of being the only source.
- `canon init` and `canon migrate` ignore lines also cover `.canon/dashboard-snapshot/`, `.canon/learn/`, `.canon/r2/` and `.canon/archive/kind=scenario/`.

### Fixed
- The dashboard drains the request before closing, so a client always receives an early refusal.

### Upgrading
1. In an existing repo, run `canon migrate` once to add the new ignore lines.
2. Polish briefs that now report advisories, or waive a finding with a reason.
3. Fix scripts that pass a `--project-id` naming no configured spec root; they now exit `2`.

## 0.25.0 (2026-10-21)

Brief approval holds back only the change it approves, `canon dashboard` works in any repo and can approve briefs, and 0.24.0's deprecated spellings are removed.

### Breaking
- Removed 0.24.0 spellings: `--change`, `--project`, `--subject`, `--actor`, `--run` gain `-id`; `--kind evidence_record` becomes `--kind evidence`.
- `canon finding close --disposition rejected|deferred` now requires `--reason` (`FINDING_REASON_REQUIRED`).

### Added
- `canon dashboard` runs in any repo (binary embeds the app; `--port` if taken); `/briefs.html` approves briefs like `canon brief approve --change-id <id> --by <name>`, refused if changed or blocked.
- `canon subject unadopt <change> --subject-id <id>` moves a draft change off a subject; `change new --subject-id` and `subject adopt` warn when the subject is building, verifying or shipped.
- `finding close --reason` is stored as an optional `reason` on the closing version and shown in `finding list`.

### Changed
- Evidence needs approval only from the changes a scenario's `@flow:<change>.<F-id>` tags name (untagged: the subject's newest approved change); an untagged pending draft is outside scope.
- `canon skills install` deletes unedited files the bundle no longer ships and reports edited ones; `skills check` (`SKILLS_DRIFT`) and `skills doctor` name each orphan.

### Upgrading
1. Replace the removed spellings in scripts and add `--reason` to `finding close --disposition rejected|deferred`.
2. Run `canon skills install` once to prune files 0.24 shipped that 0.25 no longer does.

## 0.24.1 (2026-10-21)

A fixed blocker now re-verifies only the scenarios it names.

### Added
- `canon finding add` takes a repeatable `--scenario-id` (`FINDING_UNKNOWN_SCENARIO` for an unknown id), stored as an optional `scenario_ids` list on the Finding record; older records read unchanged.

### Changed
- After a `fixed` close of a finding with `scenario_ids`, only the named scenarios with evidence need newer evidence; `gate check`, ship and `status` agree.

## 0.24.0 (2026-10-19)

Each concept gets one flag name across every command, and evidence batches bind each attachment to the scenario it belongs to.

### Breaking
- `evidence add --all-scenarios` refuses a bare `--artifact <path>`; use `--artifact <scenario-id>=<path>` or let the report carry attachments per test.
- A report attachment that is missing or over the size limit is refused, naming the case and path; nothing is written.

### Added
- Reports can name which file belongs to which test: JUnit `[[ATTACHMENT|<path>]]` lines in `<system-out>` and Cucumber JSON `embeddings`.
- `canon schema <command>` lists deprecated spellings as `deprecatedAliases`.

### Changed
- Flags whose value is a record or entity id become `--<noun>-id`: `--change`, `--project`, `--subject`, `--actor`, `--run` → `--change-id`, `--project-id`, `--subject-id`, `--actor-id`, `--run-id`.
- `--kind` values of `query`, `export` and `purge` drop the `_record` suffix (`evidence_record` → `evidence`); the record's own `kind` field, ledger paths and `canon.yaml` routing keys keep it.
- The old spellings still run until 0.25.0, warning on stderr and adding `meta.deprecated` to JSON; `<kind>_record` is accepted for every `--kind`.

### Upgrading
1. Switch scripts to the new flag names and `--kind` values; the old ones warn until 0.25.0.
2. If a batch passed screenshots as bare `--artifact`, let the report carry them per test or use `--artifact <scenario-id>=<path>`.

## 0.23.0 (2026-10-18)

The working set keeps only current records: superseded versions move to `.canon/archive`, evidence stops carrying attachments, reviews pin verdicts and checks, and artifact bytes can live off git.

### Breaking
- `evidence add --drop-attachment` and `--drop-reason` are removed (exit 2), with the evidence `attachment_drop` field and the `EVIDENCE_CARRY_BLOB_MISSING` code; evidence binds only the files its own write names.
- Review JSON `pins.evidence: [{key, digest}]` becomes `pins.checks: [{role, verdict, checks: [...]}]`; `Review.scenario_id` is optional, `change_id` is new.
- `canon query` reads the ledger only; add `--history` to include superseded versions; `divergence resolve|defer|accept` stage and promote in one run (`--no-promote` stages only).
- Reviews predating 0.23 pins do not count until `canon migrate` pins them; a transition needing the review is refused as `unreviewed-promotion`.

### Added
- `.canon/archive/kind=<k>/…` holds superseded versions (one ledger file per key); `canon query --kind <kind> --history` returns all; `canon ledger compact [--dry-run]` moves them once.
- `canon.yaml` `artifact_store: { backend, prefix }` (`local` default, or an `s3` tier); `canon artifacts verify [--full]` checks bound files; exit 1 missing or altered, 2 store unreachable.
- `canon artifacts migrate --to <tier> [--dry-run]` uploads blobs, writes `artifact_store:`, removes local copies and git-ignores `.canon/artifacts/`; no way back.
- `canon review add --change <slug>` reviews a chore as a whole; `canon migrate` re-pins still-current reviews and accepted divergences.

### Changed
- A review pins its scenario digest plus per-role latest verdict and check identity; a chore is satisfied by one change-level review or current signed reviews of every evidenced scenario.
- Evidence, finding and divergence stage under `.canon/ledger/_staging/` and are committed by `canon gate promote`.

### Upgrading
1. Run `canon migrate` once and commit the result (CI needs `fetch-depth: 0`); until then old reviews do not count.
2. Remove `--drop-attachment`/`--drop-reason` from scripts; add `--history` to `canon query` calls reading superseded versions; read `pins.checks`.
3. Optional: `canon artifacts migrate --to <tier>` moves artifact bytes off git.

## 0.22.0 (2026-10-17)

Gates fail closed on policy drift and unverified fixes, a tracked known gap can be accepted without a false `faithful` verdict, and every refusal has a hint. 0.21 deprecated names are removed.

### Breaking
- Removed (usage errors now): `context-pack create`, `prompt register`, `divergence stage`, `demo attest`, two-positional `subject status <id> <state>`; `meta.deprecated` is gone.
- `canon gate check` exits 1 and `subject status --to shipped`/reopen is refused (`POLICY_CHANGED_SINCE_APPROVAL`, `POLICY_APPROVAL_UNREADABLE`) when the policy differs from its approved digest.
- A blocker closed `fixed` keeps blocking (`open-blocker`, waivable with `--override-reason`); an approved chore refuses shipping (`uncovered-cell`) until every evidenced scenario has newer evidence.
- While the brief has blockers, `canon status` shows `canon brief check --change <slug>`, not the human stop.

### Added
- `canon divergence accept --project-id <root> --scenario-id <id> --reason <text> --tracking <ref> [--expiry YYYY-MM-DD] --reviewer <id> --role reviewer` accepts a `divergent` scenario as a gap.
- `canon policy show [--json]` prints the policy digest and approval state (`none`, `approved`, `unapproved`, `changed`, `unreadable`).
- `canon change new` on a shipped subject prints the reopen command.

### Changed
- `canon brief approve` writes RFC 3339 UTC time (date-only `Approved:` lines still read); every refusal has a `hint` (stderr `hint: …`; JSON `error.hint` string).
- `meta.next` after writes follows the same brief-first rule as `status`.

### Upgrading
1. Switch scripts to the 0.21 names (`context-pack new`, `prompt add`, `divergence add`, `demo add`, `subject status <id> --to <state>`); drop any branch reading `meta.deprecated`.
2. If `canon gate check` now exits 1 on policy, have the human run `canon policy approve --by <human> --note "<words>"`, or restore the approved policy files from git.
3. After a blocker closed `fixed`, or an approved chore, re-record with `canon evidence add --all-scenarios …` and re-review before `--to shipped`.

## 0.21.1 (2026-10-16)

Patch release: clearer refusals for outside-the-repo evidence, and `--reason` on every status transition.

### Added
- `canon subject status <id> --to <state> --reason "<text>"` is accepted on any transition, stored as optional `status_reason`. Reopen still requires `--reason`.

### Changed
- Refusals for evidence/review files outside the repository now carry a hint (copy it under the repository) and JSON `error.field` names the flag.

### Removed
- Error code `SUBJECT_REASON_UNEXPECTED`; drop any branch that handled it.

## 0.21.0 (2026-10-16)

One verb grammar, `meta.next` on every write so agents need not call `canon status`, declared agent roles, a core-plus-role skill, and attachments that carry forward on re-attestation.

### Breaking
- `canon evidence add` no longer refuses with `EVIDENCE_REFUSED` when earlier attachments are not repeated; they carry forward. An identical repeat returns unchanged (exit 0).
- Write commands answer `{ data, meta }`; read `.data` (e.g. `dispatch begin` `run_id` is `.data.run_id`). Write output ends with `next: <command> — <why>`; `status`/`meta.next` steps gain `role`.
- `review add` without a provenance flag and invalid enum values are `USAGE` errors; `CANON_ROLE` outside `planner`, `implementer`, `reviewer`, `orchestrator` is `UNKNOWN_ROLE`.

### Added
- Verb grammar: `canon context-pack new`, `prompt add`, `divergence add`, `demo add`, `subject status <id> --to <state>` (without `--to` it shows).
- `meta.next: [{ command, why, actor, role }]` on every successful write; roles via `CANON_ROLE` or global `--as <role>` (flag wins); other roles' steps become `meta.waitingOn`.
- Attachments carry forward (`carried`); a named file replaces its binding; `--drop-attachment <path> --drop-reason <text>` drops one; `EVIDENCE_CARRY_BLOB_MISSING` (exit 2) if a blob is lost.
- `canon schema` gives each command `roles`, `example`, `requiredOneOf`; bare `canon schema` lists the declared role's commands, `--all` all; `--fields a,b` on `status`, `export`, `context`.
- The skill is a shared core plus `reference/role-*.md` per role; `--role` on `evidence add`/`review add` defaults to the declared role.

### Changed
- Deprecated until 0.22.0 (stderr warning): `context-pack create`, `prompt register`, `divergence stage`, `demo attest`, `subject status <id> <state>`; `subject status`, `format` are `write`.

### Upgrading
1. Run `canon skills install` to get the 0.21 skill.
2. Switch to the new spellings before 0.22.0 (`context-pack new`, `prompt add`, `divergence add`, `demo add`, `subject status <id> --to <state>`).
3. Read `.data` and `.meta` of write JSON; match the leading lines of write output, since `next:` is now last.

## 0.20.0 (2026-10-15)

Agents can drive the CLI without `--help`: `canon schema` describes every command, all take `--json`, every refusal has a stable code, lists are paged, and `purge` deletes only a reviewed plan.

### Breaking
- `canon purge --dry-run` is removed; use `--plan`, then `--confirm <planDigest>`. A bare `purge` is refused with `PURGE_PLAN_REQUIRED`. `canon learn request` is removed; use `canon learn approve`.
- Stderr errors are `canon <command path>: <CODE> — <message>` plus optional `hint:`; match the code, not old `refused —` forms. A multi-violation refusal is one error.
- `query`, `finding list`, `export`, `divergence status` return at most 100 records by default; pass `--all` or follow `nextCursor`.
- A closed stdout (`canon … | head`) ends canon by SIGPIPE (exit 141) instead of panicking with exit 101.

### Added
- `canon schema [<command path>…] [--json] [--errors]` describes the command tree; unknown path is `UNKNOWN_COMMAND`. Exit codes keep meaning (0 ok, 1 gate/operational, 2 refusal/usage).
- Every command accepts `--json`: `{ "data", "meta" }` or `{ "error": { "code", "message", "hint", "retryable" } }`; `statusVersion` stays `3`. Errors have stable codes; clap usage errors are `USAGE`.
- `query`, `finding list`, `divergence status`, `export` take `--limit <n>` (default 100), `--cursor`, `--all`; `meta` has `hasMore`, `nextCursor`; `--fields a,b,c` on `query`, `finding list`.
- `canon purge --kind <kind> --before <time> --plan` prints a `planDigest`; `--confirm <digest>` deletes only if the plan is unchanged, else `PLAN_CHANGED`.

### Fixed
- `canon … | head` no longer panics; `canon schema "evidence add"` (quoted path) is accepted.

### Upgrading
1. Run `canon skills install` to get the 0.20 skill.
2. Replace `canon purge --dry-run` with `--kind <kind> --before <time> --plan`, then rerun with `--confirm <planDigest>`; replace `canon learn request` with `canon learn approve`.
3. Scripts reading all records from `query`, `finding list`, `export`, `divergence status` must pass `--all` or follow `meta.nextCursor`; match error codes, not `refused —`.

## 0.19.0 (2026-10-15)

The brief becomes a PRD that canon can check: a fixed skeleton with numbered flow steps, `canon brief check`, a digest-bound approval, flow-step coverage, a chore brief, and a configurable language.

### Breaking
- `canon change new` no longer writes `tasks.md`; an existing one is still read, and `gate task` and `evidence add --task` are unchanged for imported plans.

### Added
- `canon change new` writes a fixed brief skeleton (Intent … Out of scope) with flow ids `F1`, `F2`, …; `--kind chore` writes a short brief.
- `canon brief check [--change <slug>] [--json]` reports blockers (`brief.*`) and advisories (`prose.*`); exit 2 on blockers; `<!-- canon:waive <rule-id> <section-key> "<reason>" -->` waives one rule.
- `canon brief` prints the brief's state; `canon brief approve --change <slug> --by <human> --note "<words>"` binds `Approved:` to the brief's sha256 and refuses while blockers remain.
- `canon scenario new --flow <F-id>` tags it `@flow:<change>.<F-id>`; `canon status` lists each flow step with its scenarios and review state (`--json` adds `flow[]`).
- `canon init --language <tag>` writes `language:` to `canon.yaml`; templates and prose rules ship for `en` and `ko`.
- The skill gains five references: `brief-shape`, `brief-clarify`, `brief-harden`, `brief-align`, `brief-polish`.

### Changed
- A brief changed after approval reads as unapproved (`BRIEF_CHANGED_SINCE_APPROVAL`); the ship guard also refuses on brief blockers.
- An `Approved:` line without a digest stays approved with an advisory; coverage rules no longer fire on a new scope before it is approved.

### Upgrading
1. Run `canon skills install`, and re-approve briefs whose `Approved:` line has no digest with `canon brief approve`.
2. Make scripts that read `tasks.md` treat it as optional.

## 0.18.0 (2026-10-13)

One `evidence add` now attests every scenario a test report covers, one `review add` reviews a batch, a shipped subject can be reopened in its approved scope, and a change can have several subjects.

### Breaking
- `Change.subject_id` is now `subject_ids`, a list (`Change` schema generation `2`); generation-1 records read as a one-element list.
- `canon query --kind change` returns only each change's current version; it used to return every version.

### Added
- `canon evidence add --project-id <root> --all-scenarios --report <fmt>:<path> …` writes one record per indexed scenario with a case in the report; all or nothing.
- `canon review add` takes repeated `--scenario-id` and `--scenario-ids-from <file|->` for an all-or-nothing batch with one reviewer and pin.
- `evidence add --task --report` with no scenario id binds every case in the report; `--report swift-testing:<path>` reads `swift test --experimental-event-stream-output`.
- `canon subject status <id> --to verifying --reason "<why>"` reopens a `shipped` subject; outside the approved scope it exits 1 naming the brief to approve.
- `canon subject adopt <change> --subject <other>` adds a second subject to a change; `canon status` flags a shipped subject whose ship guard would now fail (`statusVersion` stays `3`).
- `canon finding list --change-id <id> [--open] [--json]` prints a change's committed findings; `canon skills install` and `doctor` end with an `owned-paths:` list of globs for ignore lists.

### Changed
- `--reason` is required for a reopen and refused on any other transition (exit 2); `canon skills check` reports a formatter-only rewrite as `formatter-rewritten`, not `stale` (still exit 1).
- Fabrication markers `"would pass"`, `"TBD"`, `"n/a"` match only as whole words; `canon report` fails (exit 1) on a non-sqlite `hot` db file.

### Upgrading
1. Run `canon skills install` to refresh the skill and see the `owned-paths:` ignore list.
2. Make scripts expect one row per change from `canon query --kind change`, and match `formatter-rewritten` as well as `stale` from `canon skills check`.

## 0.17.0 (2026-10-12)

canon keeps its specs, its changes and every approval under `.canon/`, reads external plans without writing into them, asks which harnesses get the skill, and `canon migrate` moves a 0.16 repo over.

### Breaking
- The spec layout drops the `features/` level and the default spec root is `.canon/specs` (was `specs`); a root still holding `features/` is refused, naming `canon migrate`.
- `Approved:` is read only from `.canon/changes/<change>/brief.md`; an external plan gets a pointer `brief.md` (`Source: <path>`).
- `canon status --json` is `statusVersion` 3: the `brief` object is `{approved, enforced, brief?, briefExists, source?, …}` and `proposal` is gone.
- `canon change new` writes `.canon/changes/<slug>/brief.md` and `tasks.md` instead of `openspec/changes/<slug>/`; `canon init` no longer creates `openspec/changes/`, and `plans:` is `sources: []`.
- Skill providers are no longer inferred from `.agents` or a Claude+Codex fallback; with no install lock and only `.agents`, pass `--providers`.

### Added
- `canon migrate [--dry-run] [--repo <dir>]` moves a 0.16 or earlier repo to the 0.17 layout, idempotently; it exits 2 and writes nothing on uncommitted changes under a path it moves.
- `.canon/changes/` is a native plan source (dialect `canon`), read first by `ingest plans`, `gate task`, `evidence add --task`, `dispatch --task` and `status`.
- `canon.yaml` gains `skills: { providers: [claude, codex, omp, pi] }`; `canon init` asks which harnesses get the skill, or takes `--providers a,b|none`; `skills doctor` flags `stray:`.

### Changed
- `canon skills install|check|doctor` follow `skills.providers`, else the install lock, then detected harnesses; `--providers` on install rewrites `canon.yaml`.
- `canon init` on an existing repo also adds missing `.gitignore` lines.

### Upgrading
1. Install 0.17.0, run `canon migrate --dry-run`, commit anything uncommitted under a path it moves, run `canon migrate`, and commit the result.
2. Run `canon skills check` and `canon skills doctor`; update `canon status --json` readers from `brief.proposal` to `brief.brief`, `brief.briefExists`, `brief.source`.
3. Record approvals in `.canon/changes/<change>/brief.md`; repos with `{ dialect: openspec, root: . }` keep it as an external source.

## 0.16.0 (2026-10-12)

After one human approval the agent can drive on its own: one approval per scope, promote on write, a self-refreshing scenario index, policy levels, review artifacts, and checked legacy reviews.

### Breaking
- `evidence add` under an unapproved brief and `subject status --to shipped` without `Approved:` refuse with `unreviewed-promotion <subject>` (exit 1); `--override-reason` waives.
- `gate check` and shipping exit 1 with `uncovered-cell <root>` when a changed root's index refresh is refused.
- `canon status --json` is `statusVersion: 2` (`next[].actor`, `subjects[].brief`, `policy.level`); the human step text changed.
- The `strict` starter policy now begins `# canon policy level: strict` (new `policy_digest`); `canon skills check` exits 1 when the lock's `canon_version` is missing or not this canon's.

### Added
- One approval per scope: only a new subject or scope change needs the human; `Approved:` line plus `canon policy approve --by <human> --note "<words>"` approves both.
- `canon evidence add --override-reason <line>` attests despite a brief refusal; the record gains `brief_override`, listed by `status` and `gate check` without failing.
- `--promote`/`--no-promote` on write commands; `write: { promote: auto }` in `canon.yaml` promotes on write (`canon init` sets it for new repos).
- A stale scenario index is rebuilt from `.feature` files by `gate check`, `status`, `subject status`, `review add`, `evidence add`; removed scenarios get a `removed: true` generation.
- `canon init --policy light|standard|strict` (default `strict`); `review add --artifact <path>` stores files under `.canon/artifacts/sha256/`; the skills lock records `canon_version`.

### Changed
- Pre-0.15 reviews are checked against the scenario at the pinned commit (undecidable is never a violation); `evidence add --task` and `gate task` read `tasks.md` as is.

### Upgrading
1. Re-run `canon skills install` (with your `--providers`) and `canon init` (refreshes the `AGENTS.md` block); until then `skills check` exits 1.
2. Add `.canon/audit/`, `.canon/scenario-index.lock`, `.canon/artifact-store.lock` to `.gitignore`; set `fetch-depth: 0` on the CI checkout running `gate check`.
3. Record each brief approval as an `Approved:` line or pass `--override-reason`; update scripts matching `status` step text or parsing `--json`; optionally add `write: { promote: auto }`.

## 0.15.0 (2026-10-11)

Reviews pin what they saw, re-attesting cannot silently drop bound files, external audits sit beside declared evidence, and the policy gets an approver.

### Breaking
- A new latest `canon evidence add` record omitting files the previous one bound is refused (exit 2); re-bind them or pass `--drop-attachment <path>` with `--drop-reason <text>`.
- The failure-class list has ten classes: `false-success` is added; a latest `refuted` audit is `false-success`, refused by the ship guard even with `--override-reason`.
- Under `require_review`, only a `signed` review qualifies, and a pinned one only while its pins match; otherwise `unreviewed-promotion` ("stale review").

### Added
- `canon review add` pins the scenario digest and latest evidence records; `--outcome signed|indeterminate|unavailable` (default `signed`), `--reviewer-provider|-model|-harness`.
- `canon evidence add --kind audit` records an external re-check (`--evaluator-id|-version|-digest`, `--audit-result confirmed|refuted|indeterminate`).
- `spec_coverage.require_audit: { rate, seed, scope }` samples scenarios deterministically; a sampled one without a confirmed audit is `uncovered-cell`.
- `canon policy approve --by <who> [--note]` writes `.canon/policy.approval.json`; `gate check` and `status` advise while the policy is unapproved or changed.
- `canon status` counts stale/unsigned reviews and audits (`--json`: `staleReviews`, `unsignedReviews`); `gate task` warns when evidence has no attachment and its ref is a canon command.

### Changed
- Pre-0.15 reviews carry no pins and keep qualifying; `finding add|close` resolve short SHAs (unknown refused); the access audit is written beside the `canon.yaml` read.

### Upgrading
1. Re-review (`canon review add`, same reviewer) to pin a scenario; until then it can change without the review going stale.
2. Have a human run `canon policy approve --by <who>` and commit `.canon/policy.approval.json`.
3. Update scripts that parse the failure-class list or re-attest with fewer files; re-run `canon skills install`.

## 0.14.0 (2026-10-11)

The skill becomes a working loop for agents, `canon init` sets that loop up, bound evidence stays provable, units and reviews carry a session, and `canon status` says what to run next.

### Breaking
- Write-command success lines now end with the write mode (e.g. ``— written directly; nothing to promote``); `finding add --introduced-by self` is refused (use `--reviewer <me>`).
- `evidence add --report` refuses a `faithful` verdict when a bound case failed; `require_review.distinct_actor` also rejects a review whose session equals an evidence session.

### Added
- `canon status [--json]` lists subjects, gaps, policy warnings, ends with `next:`; `canon change new <slug> --subject <id> --title <t>` scaffolds, imports, adopts a change.
- `canon init` writes a starter `.canon/policy.yaml`, an `AGENTS.md` block and an `openspec` plans source (`--no-agents-md`, `--no-policy` opt out); `--session-id` on evidence/review/finding.
- `evidence add --artifact/--report` copies bound files into git-tracked `.canon/artifacts/`; `canon evidence vault` backfills; `--max-artifact-mib <N>` raises the 25 MiB limit.

### Changed
- `gate check` re-checks bound files against stored blobs (`stale-evidence`); a report case binds a scenario only by its own id; `gate task` re-imports the flipped change.
- Re-running `canon init` leaves `canon.yaml` alone, refreshes only the `AGENTS.md` block, exits 0; the skill opens with an 8-step loop.

### Fixed
- `gate task` is no longer slow with large plans-root directories; a plan import keeps the change's `subject_id` when the plan names none.

### Upgrading
1. Add `{ dialect: openspec, root: . }` to `plans.sources` (pre-0.14 repos keep `[]`) for `change new`; commit `.canon/artifacts/`; run `canon evidence vault` once.
2. Re-run `canon skills install`; update scripts parsing write-command output; if an adopted change lost its subject, run `canon subject adopt <change> --subject <id>`.

## 0.13.1 (2026-10-10)

Codex agents can now discover canon: the Codex skill is installed where Codex reads it.

### Fixed
- `canon skills install` projects Codex to `.agents/skills/canon/SKILL.md` (the old `.codex/skills/canon.md` was never read) and migrates the legacy projection, keeping edited files.
- `canon skills check` (exit 1) and `canon skills doctor` report any remaining legacy projection with the fix command.

### Upgrading
1. Re-run `canon skills install`; Codex does not see canon until you do.
2. If you use the developer-only `canon/skills-dev` materializer (now writes `.agents/skills/<name>/SKILL.md`), delete old `.codex/skills/<name>.md` files by hand.

## 0.13.0 (2026-10-09)

`canon context --json` carries a typed policy summary, and unknown `policy.yaml` keys fail the gate.

### Breaking
- In `canon context --json`, `spec_coverage`, `evidence_binding`, `review.requireReview` are JSON objects, not strings; unusable is `{"invalid": "<detail>"}`. `capabilityVersion` is 5.
- `canon gate check` reports an unknown top-level `policy.yaml` key (e.g. the typo `spec_coverag`) as `uncovered-cell <key>`, exit 1.

### Upgrading
1. Update consumers that parsed the old policy strings to read the fields directly and check for an `invalid` key instead of an `INVALID` prefix.
2. Fix or remove any unknown top-level key in `.canon/policy.yaml`.

## 0.12.0 (2026-10-09)

Ledger commands fail loudly on an invalid `canon.yaml`, and an opt-in independent-review gate is added.

### Breaking
- Commands that read or write the ledger exit 2 naming `canon.yaml` and the parse error instead of silently using the default ledger; a legacy `tiers: git:` layout now refuses.

### Added
- Opt-in `spec_coverage.require_review` (`scope`, `distinct_actor`, `block_on_findings`): `gate check` reports in-scope scenarios without another actor's review as `unreviewed-promotion`.
- Ninth failure class `open-blocker`: an open `blocker` finding on a change the subject adopted.
- `canon subject status` runs the same checks on entering a scoped status and refuses on gaps; `--override-reason "<one line>"` (with `--actor-id`) waives only `unreviewed-promotion`/`open-blocker`.
- With `block_on_findings`, an unreadable finding record is a `malformed-evidence` violation that no override waives.
- `canon context` lists finding and review fields and the `require_review` setting; `--json` adds a `review` object and `capabilityVersion` 4.

### Upgrading
1. Fix any `canon.yaml` that only worked through the old fallback; rewrite a legacy `tiers: git:` layout to `tiers: { local: { backend: git, root: .canon/ledger } }`.

## 0.11.0 (2026-10-09)

Experimental, off-by-default binding of evidence to files your own runner or agent produced; canon still never runs a test.

### Added
- `canon evidence add --artifact <path>` binds any repository file by sha256.
- `canon evidence add --report junit:<path>` or `cucumber:<path>` parses the report, records the matched case and outcome, and refuses a `faithful` verdict over a failed case.
- Policy `experimental.evidence_binding` with `mode: off | warn | require`, minimum `strength`, and optional filters; repos that do not set it are unaffected, and the shape may change.

## 0.10.0 (2026-10-08)

Golden-path-only specs become visible through scenario case tags.

### Added
- `@case:<value>` scenario tag (`happy`, `failure`, `edge`), set by `canon scenario new --case` and indexed by `canon inventory sync`.
- Opt-in `spec_coverage.require_cases: [failure]` reports feature surfaces with no failure-path scenario; `canon subject status <id> --to shipped` refuses on the same rule.
- `canon context` prints `exclude_lanes` and `require_cases`.

### Upgrading
1. Before setting `require_cases`, tag existing failure-path scenarios; untagged scenarios satisfy no case.

## 0.9.1 (2026-10-07)

Fixes the `@journeykit/canon` launcher's exit status.

### Fixed
- The launcher in 0.8.0–0.9.0 always exited 0, hiding refusals and a red `canon gate check`; it now passes the binary's exit code through.

## 0.9.0 (2026-10-07)

The Gherkin `@subject:<id>` tag becomes the only subject-to-scenario link.

### Breaking
- `canon report`'s Subjects panel and the `verifying → shipped` gate count scenarios carrying `@subject:<id>` in the latest `canon inventory sync`; shipping is refused when a subject owns none.

### Removed
- The never-populated `Subject.scenario_ids` list (older records still read).

### Upgrading
1. Tag each subject's scenarios with `@subject:<id>`.
2. Re-run `canon inventory sync` before moving a subject to `shipped`.

## 0.8.0 (2026-10-03)

Provider projections consolidate into a single `canon` skill, with stricter signed-approval and quarantine boundaries.

### Breaking
- Ingest is metadata-only: source bytes stay external while canon records metadata and provenance.
- Signed approval and quarantine workflows have stricter requirements.

### Changed
- Provider projections are consolidated into a single `canon` skill.

### Upgrading
1. Update integrations to the current parser generations before migrating.
2. Review existing approval and quarantine workflows against the stricter requirements.
