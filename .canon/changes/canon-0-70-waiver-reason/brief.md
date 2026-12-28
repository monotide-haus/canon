---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "선언, 면제, 거두기, 읽기의 옵션과 답을 한 번에 정한다"
  - rule: "prose.length"
    section: "detail"
    reason: "상황마다의 종료 값과 코드 표가 계약이다"
---

# 워크플로 면제를 사유로 적고, 잘못 적은 면제는 기록을 남기고 거둔다

Source: 이 저장소의 이슈 #422.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A command that withdraws a waiver and keeps the record of it, and a waiver that names the reason of the trigger it stands on, so that `gate check` can refuse one that names none." (이슈 #422, Expected) | F1~F4 | canon의 트리거에는 사유를 적을 자리가 없어 선언을 더한다. 사유 없는 면제는 적을 때 거절하고, `gate check`는 거절하지 않는다. 이미 적힌 면제는 그대로 선다 |
| "optional list of non-empty workflow role names permitted to waive this trigger; empty means the trigger cannot be waived." ([0.59 워크플로 관문](.canon/changes/canon-0-59-workflow-gates/brief.md)) | F1. 사유도 트리거의 선택 목록이다 | 사유 목록이 비면 「면제 불가」가 아니고 사유를 묻지 않는다. 지금 저장소가 그대로 돌아야 한다 |
| "a completion MUST be backed by the evidence set required by its policy and risk tier" ([설계](ARCHITECTURE.md#3-every-completion-has-evidence)) | F3. 거둔 면제는 요구를 채우지 않는다 | 없음 |
| "A waiver discards no record." ([0.62 워크플로 요구](.canon/changes/canon-0-62-2-workflow-demands/brief.md)) | F3. 거두어도 면제 기록은 남고, 거둔 기록이 더해진다 | 없음 |
| "One waiver, or one change with every required step done, answers a requirement for the whole pull request." ([0.62 워크플로 요구](.canon/changes/canon-0-62-2-workflow-demands/brief.md)) | F3. 거두면 그 답이 없어져, 그 면제에 기대던 다른 변경도 다시 요구받는다 | 없음 |
| "Trigger waivers stay as today. They name no workflow, so waiver roles remain claims" ([0.62 역할 묶기](.canon/changes/canon-0-62-role-binding/brief.md)) | F2, F3. 사유도 적는 이의 주장이고, 거두는 데는 역할을 묻지 않는다 | 거두면 검사가 더 요구할 뿐이다 |
| "why a workflow step is skipped or a trigger waived" (`rationale`), "why a record or refusal waiver exists" (`reason`) ([CLI 낱말표](docs/design/cli-vocabulary.jsonl)) | F2, F3. 자유 글은 `--rationale`, 새 옵션은 `--waive-reason` | `--reason`은 다른 뜻의 글 옵션이라 쓰지 않는다. `rationale`의 뜻에 면제를 거두는 까닭이 더해진다 |

## Intent

`canon workflows waive`는 변경 하나에서 트리거의 요구를 면제한다. 적는 것은 역할과 자유 글의 까닭이다.

- 저장소가 「이런 사유일 때만 면제한다」고 정해도 트리거에 적을 자리가 없다. 어느 사유였는지 검사가 말하지 못한다.
- 잘못 적은 면제를 거두는 명령이 없다. 한 pull request만 면제하는 `--one-pr`이 아니면 계속 선다.
- 트리거의 이름을 바꾸거나 허용 역할을 빼면, 앞서 적은 면제 때문에 `canon gate check`가 계속 실패한다.

## Desired outcome

잘못 적은 면제를 기록을 남긴 채 거둘 수 있고, 사유를 선언한 트리거의 새 면제는 어느 사유인지 말한다.

- 이미 적힌 면제는 사유가 없어도 그대로 선다.
- 올린 뒤에도 사유를 선언하지 않은 저장소의 `waive`와 `gate check`는 답이 같다. 면제가 있는 변경의 `workflows status`에만 `waivers:` 줄이 더 나온다.
- ==**`waive_reasons`를 적기 전에 canon을 돌리는 곳을 모두 올린다.**== 이전 판은 모르는 키가 든 워크플로 설정을 읽지 못해 실패한다.
- 이전 판은 거두기를 모르고 그 면제를 계속 센다. 검사를 돌리는 곳을 올려야 거두기가 검사에 반영된다.
- 기존 시나리오는 바뀌지 않는다. 지금의 면제 시나리오는 사유를 선언하지 않는다.

## User flow

1. F1 저장소 관리자가 트리거에 사유 이름을 적는다 → `canon workflows check`가 통과한다 → 그 트리거의 새 면제는 사유를 묻는다.
2. F2 허용 역할의 에이전트가 `canon workflows waive`에 사유를 준다 → 면제가 사유와 함께 적힌다. 사유를 빼거나 없는 이름을 주면 → 고를 수 있는 이름을 듣고 아무것도 적히지 않는다.
3. F3 에이전트가 잘못 적은 면제를 `canon workflows unwaive`로 거둔다 → ==**요구가 다시 서고, 면제와 거둔 기록이 둘 다 남는다.**==
4. F4 리뷰어가 `canon workflows status`나 `canon gate check`를 읽는다 → 어느 면제가 어느 사유로 서 있고 무엇이 거두어졌는지 본다.

## Step detail

User names: `canon workflows waive`, `canon workflows unwaive`, `canon workflows check`, `canon workflows status`, `canon workflows done`, `canon gate check`, `canon status`, `canon.yaml`, `workflows.triggers`, `waive_reasons`, `waive_roles`, `--trigger`, `--workflow-role`, `--waive-reason`, `--rationale`, `--actor`, `--session`, `--dry-run`, `--json`, `--one-pr`, `--diff`, `CONFIG_INVALID`, `INPUT_INVALID`, `MISSING_ARGUMENT`, `INVALID_VALUE`, `WORKFLOW_NOT_FOUND`, `WORKFLOW_TRIGGER_UNKNOWN`, `CHANGE_NOT_FOUND`, `waiveReason`, `data.event.waive_reason`, `data.withdrawn`, `data.waivers[]`, `data.waivedRequirements[].reason`

### F1 사유 선언

- `workflows.triggers` 항목에 선택 목록 `waive_reasons`가 생긴다. 값은 트리거 id와 같은 모양의 이름이다.
- 이름이 겹치거나 모양이 틀리면 트리거의 다른 설정 오류처럼 `CONFIG_INVALID`다. 빈 목록은 없는 것과 같다.

```yaml
- id: ui
  paths: [<경로 패턴>]
  require_workflows: ["design@1.0.0"]
  waive_roles: ["secretary"]
  waive_reasons: ["copy-only", "revert"]
```

### F2 사유를 적는 면제

`canon workflows waive <CHANGE_ID> --trigger <ID> --workflow-role <ROLE> --waive-reason <ID> --rationale <TEXT>`

| 상황 | 답 |
|---|---|
| 사유를 선언한 트리거에 `--waive-reason`이 없다 | 종료 값 2, `INPUT_INVALID`, `MISSING_ARGUMENT`, 고를 수 있는 이름 |
| 목록에 없는 이름이다 | 종료 값 2, `INPUT_INVALID`, `INVALID_VALUE`, 고를 수 있는 이름 |
| 사유를 선언하지 않은 트리거에 `--waive-reason`을 준다 | 종료 값 2, `INPUT_INVALID`, `INVALID_VALUE`, "trigger `ui` declares no `waive_reasons`" |

- 첫 줄의 글은 다음과 같다.

```
trigger `ui` names the reasons a waiver stands on: pass --waive-reason with one of copy-only, revert
```

- 거절하면 아무것도 적지 않는다. `--dry-run`도 같은 답이다.
- 적힌 면제의 `--json`은 `data.event.waive_reason`을 담는다. 일괄 입력의 키는 `waiveReason`이다.
- 사유를 선언하지 않은 트리거의 명령과 답은 지금과 같다.

### F3 거두기

`canon workflows unwaive <CHANGE_ID> --trigger <ID> --rationale <TEXT>`

- `--rationale`은 비우지 못한다. `--actor`, `--session`, `--dry-run`, `--json`은 `waive`와 같고, 역할은 묻지 않는다.
- 그 변경에 그 트리거로 서 있는 면제를 모두 거둔다. `--one-pr` 면제도 든다.
- 면제 기록은 고치지 않고 거둔 기록을 더한다. `data.withdrawn`에 거둔 면제의 event id가 담기고, 글은 거둔 수와 새 event를 말한다.
- ==**거둔 면제는 어느 검사도 세지 않는다.**== 그래서 `canon gate check`, `--diff`를 준 검사, `canon status`가 그 요구를 다시 낸다. 그 면제에 기대던 pull request의 다른 변경도 다시 요구받고, shipped subject는 빨갛게 보인다.
- 모르는 트리거나 허용되지 않은 역할의 면제라서 `gate check`가 실패하던 기록도 거둘 수 있고, 거두면 그 실패가 없어진다.
- 거둔 뒤에 새로 적은 면제는 여느 면제처럼 선다.
- 거두는 이가 보지 못한 다른 복제본의 면제는 합친 뒤에도 선다.

| 상황 | 답 |
|---|---|
| 선언한 트리거인데 서 있는 면제가 없다 | 종료 값 0, 아무것도 적지 않고 `data.withdrawn`이 빈 목록 |
| 선언에 없고 그 변경에 면제 기록도 없는 트리거 | 종료 값 2, `WORKFLOW_NOT_FOUND`, `WORKFLOW_TRIGGER_UNKNOWN` |
| 없는 변경 | 종료 값 2, `CHANGE_NOT_FOUND` |

### F4 읽기

- `canon workflows status`의 글에 `waivers:` 줄이 생긴다. 트리거, 역할, 사유, 까닭, 한 pull request짜리인지, 거두었으면 누가 언제 왜 거두었는지를 적는다. `--json`은 같은 것을 `data.waivers[]`에 담는다.
- `canon gate check --diff`의 "requirements met by a waiver" 줄에 사유가 붙고, `data.waivedRequirements[].reason`에 담긴다.

```
  ui: waived on `fix-typo` by secretary, reason copy-only — one label changed
```

- 사유를 선언한 트리거인데 면제에 사유가 없으면 `reason not named`라고 적는다. 선언하지 않은 트리거의 줄은 지금과 같다.
- `gate check`는 사유가 없거나 지금 목록에 없는 면제도 센다. 판정과 종료 값은 사유를 보지 않는다.

## Acceptance

- F1: `waive_reasons`를 적은 `canon.yaml`이 `canon workflows check`를 통과한다. 실패 경로: 겹친 이름은 `CONFIG_INVALID`다.
- F2: 목록의 사유를 준 면제가 적히고 `status`와 `--diff` 검사에 사유가 나온다.
- F2 실패 경로: 사유를 빼거나 없는 이름을 주면 거절되고 기록이 늘지 않는다.
- F2: 선언 전에 적은 면제는 선언 뒤에도 요구를 계속 채운다. 검사는 `reason not named`라고 말하고 통과한다.
- F3: 면제한 변경을 거두면 `--diff` 검사가 그 워크플로를 다시 요구하고, 면제 기록 파일은 바이트가 같다. 다시 면제하면 통과한다.
- F3: 트리거 이름을 바꿔 실패하던 `gate check`가 옛 면제를 거두면 통과한다.
- F3 실패 경로: ==**면제가 없는 트리거를 거두면 아무것도 적지 않고, 없는 트리거 이름은 거절한다.**==

## Questions and assumptions

- 가정: `gate check`는 사유 없는 면제를 거절하지 않는다. 이슈는 거절할 수 있기를 바라지만, 새 canon은 사유 없는 새 면제를 적지 않으므로 남는 것은 선언 전에 적은 면제다. 거절을 원하면 따로 정한다.
- 가정: 거두는 데 `waive_roles`를 묻지 않는다. 거두면 요구가 늘 뿐이고, 누가 거두었는지는 기록에 남는다.
- 가정: 사유는 이름만 선언한다. 설명은 `canon.yaml`의 주석에 적는다.
- 가정: 거두기는 면제 하나를 고르지 않고 그 트리거의 면제를 모두 거둔다. 맞는 것이 섞여 있었으면 다시 적는다.
- 가정: 이전 판이 거둔 면제를 계속 세는 것은 막지 않는다. 막으려면 이전 판이 그 저장소를 읽지 못하게 해야 한다.

## Out of scope

- 건너뛴 단계를 거두는 명령. 같은 단계를 `canon workflows done`으로 적으면 지금도 바뀐다.
- 사유마다 다른 허용 역할, 사유를 반드시 선언하게 하는 설정.
- 면제 말고 다른 워크플로 기록(`done`, `verify`, `judge`, `retire`)을 거두는 일.

Approved: journey 2026-12-28T02:11:11Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAX6HA0W6ATE8AHZCSGHAN9Y)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAX6HA0W6ATE8AHZCSGHAN9Y) (code tree 46bd22e5d59fbf21ca15a3b89159740c656316ba) (brief sha256:8fdfad107f3bbbbb97340ceaece42fe840d7fe4b86f3e0995e975a20fa691582)
