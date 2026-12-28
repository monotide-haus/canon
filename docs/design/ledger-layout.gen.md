<!-- Generated from ledger-layout.json by `pack-docs render`. Do not edit by hand. -->

# Ledger file naming tables

## Today

| Kind | Area | Natural key today |
| --- | --- | --- |
| <a id="today-change"></a>change | — | `<change_id>` |
| <a id="today-task"></a>task | — | `<task_id>` |
| <a id="today-scenario"></a>scenario | scenario area | `<project_id>__<scenario_id>` |
| <a id="today-session"></a>session | — | `<session_id>` with `/` → `_` |
| <a id="today-run"></a>run | — | `<run_id>` |
| <a id="today-event"></a>event | — | `<run_id>-<seq:010>` |
| <a id="today-handoff"></a>handoff | — | `<id>` |
| <a id="today-review-scenario"></a>review (scenario) | scenario area | `<project_id>__<scenario_id>__<pin>` |
| <a id="today-review-change"></a>review (change) | literal `change` | `<project_id>__change-<change_id>__<pin>` |
| <a id="today-divergence"></a>divergence | scenario area | `<project_id>__<scenario_id>__<run_seq:010>__<round:06>` |
| <a id="today-trajectory"></a>trajectory | — | `<run_id>` |
| <a id="today-strategy-item"></a>strategy_item | — | `<regime_key>` with `/` → `_` |
| <a id="today-evidence-record"></a>evidence_record | — | first of `task_id`, `scenario_id`, `run_id`, else `unscoped` |
| <a id="today-subject"></a>subject | — | `<subject_id>` |
| <a id="today-finding"></a>finding | — | `<change_id>__<round:04>__<seq:04>` |
| <a id="today-overlay-ns-kind"></a>overlay `<ns.kind>` | — | join-key values joined by `__` |

## Component table

| Kind | Components |
| --- | --- |
| <a id="component-change"></a>change | `change_id` |
| <a id="component-task"></a>task | `task_id` |
| <a id="component-scenario"></a>scenario | `project_id`, `scenario_id` |
| <a id="component-run"></a>run | `run_id` |
| <a id="component-work-event"></a>work_event | `work_id`, `event_id` |
| <a id="component-item-event"></a>item_event | source and item of `item` \| `source` + `-`, `event_id` |
| <a id="component-review"></a>review | `project_id`, `scenario` + `scenario_id` \| `change` + `change_id` |
| <a id="component-divergence"></a>divergence | `project_id`, `scenario_id`, `run_seq`, `round` |
| <a id="component-trajectory"></a>trajectory | `run_id` |
| <a id="component-strategy-item"></a>strategy_item | `regime_key` |
| <a id="component-evidence"></a>evidence | `project_id`, `task` + `task_id` \| `scenario` + `scenario_id` \| `run` + `run_id` |
| <a id="component-subject"></a>subject | `subject_id` |
| <a id="component-finding"></a>finding | `change_id`, `round`, `seq` |
| <a id="component-overlay-ns-kind"></a>overlay `<ns.kind>` | its declared join-key fields, in declaration order |

## Examples

| Kind | Today | New |
| --- | --- | --- |
| <a id="example-evidence"></a>evidence | `kind=evidence_record/vocab.typed.01__570796b2d76a.json` | `kind=evidence/canon_scenario_vocab.typed.01_<d8>.json` |
| <a id="example-review-scenario"></a>review (scenario) | `kind=review/area=gate/canon__gate.check.104__addf4e86…f9ae__e7f52dd152fe.json` | `kind=review/canon_scenario_gate.check.104_e7f52dd1.json` |
| <a id="example-review-change"></a>review (change) | `kind=review/area=change/canon__change-canon-0-28__<pin>__<d12>.json` | `kind=review/canon_change_canon-0-28_<d8>.json` |
| <a id="example-finding"></a>finding | `kind=finding/canon-0-28__0002__0002__b10258db7621.json` | `kind=finding/canon-0-28_2_2_b10258db.json` |

## Why each part is there

| Part | Needed for | Measured |
| --- | --- | --- |
| <a id="part-kind"></a>`kind=` | one directory per kind; readers scan one kind | — |
| <a id="part-project"></a>project | the project id, not the tool name; scenario ids are unique only per project | this repo: `canon` 1,546 records, `platformer` 48 |
| <a id="part-digest"></a>digest | two worktrees appending for the same key produce two files, not a git add/add conflict; the archive keeps every superseded version; an identical resubmission lands on the same path | live ledger: 2,083 of 2,085 keys hold one file; ledger + archive: up to 9 |
