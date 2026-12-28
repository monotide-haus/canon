---
kind: feature
touches: []
---

# 지운 시나리오의 번호를 다시 쓰지 못하게 하고, 면을 통째로 은퇴할 때 차례를 묻지 않는다

Source: 이 저장소의 이슈 #467, #468.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([설계](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1. 다른 시나리오의 증거가 새 시나리오의 것으로 세어지지 않게 한다 | 없음. 지금은 이 문장과 어긋난다 |
| "Given a surface with one happy and one failure scenario" ([시나리오](.canon/specs/kind=feature/area=gate/advisory.feature) `gate.advisory.15`) | F2. 실패 경로만 은퇴하면 지금처럼 거절한다 | 한 번에 여럿을 은퇴하면 다 은퇴한 뒤에 남는 것으로 판정한다 |

## Intent

시나리오를 파일에서 지우고 같은 번호로 다른 시나리오를 만들면, 지운 것의 증거와 심사가 새것에 붙는다. 그래서 시험한 적 없는 시나리오가 관문을 통과한다. 또 면 하나를 통째로 은퇴할 때 실패 경로가 먼저 오면 멈춘다. 같은 목록이라도 차례를 바꾸면 된다.

## Desired outcome

==**`canon scenarios create`는 전에 다른 시나리오가 쓴 번호를 받지 않는다. 여러 개를 함께 은퇴할 때는 다 은퇴한 뒤에 남는 것으로 판정한다.**==

- 이미 같은 번호로 만들어 둔 시나리오와 기록은 그대로다. 관문이 새로 막는 것은 없다.
- 기존 시나리오는 고치지 않는다.

## User flow

1. F1 에이전트가 새 시나리오를 만든다 → 그 번호에 앞선 기록이 있으면 ==**거절되고 쓸 수 있는 번호를 본다**== → 그 번호로 만든다.
2. F2 에이전트가 없앤 기능의 시나리오를 `--input`으로 함께 은퇴한다 → 적은 차례와 관계없이 모두 은퇴된다

## Step detail

User names: `canon scenarios create`, `canon scenarios retire`, `canon scenarios supersede`, `--input`, `--id`, `SCENARIO_CONFLICT`

### F1 번호

- 파일에 없는 번호에 증거, 심사, 감사, 갈린 판정이 하나라도 있으면 `SCENARIO_CONFLICT`로 거절한다. 보관된 기록도 본다.
- 시나리오와 기록은 그 시나리오의 spec root 안에서만 찾는다. 다음 번호도 root마다 정한다.
- 거절은 그 기록이 몇 건인지와, 같은 면에서 기록도 시나리오도 없는 다음 번호를 말한다.
- 지운 시나리오를 되살리려는 것이면 git에서 파일의 그 부분을 되돌리라고 말한다. 그러면 증거가 그대로 붙는다.
- 여러 개를 한 번에 만들 때는 지금의 번호 중복과 같다. 걸린 항목에서 멈추고 그 자리를 말한다. 앞의 항목은 만들어진 채 남는다.

### F2 은퇴

- ==**묶음을 모두 검사한 뒤에 모두 적는다. 하나라도 거절되면 까닭이 무엇이든 하나도 적지 않는다.**== 지금은 거절되기 전의 것이 적힌 채 멈춘다. 은퇴는 되돌릴 수 없으므로 바꾼다.
- 면에 남는 시나리오는 묶음에 든 것을 모두 뺀 뒤에 본다. `retire` 묶음과 `supersede` 묶음에 같다. 두 명령을 한 묶음에 섞지는 못한다. 남는 것이 없으면 거절하지 않는다. 남는 것에 실패 경로가 없으면 지금처럼 거절한다.
- 미리보기도 같은 판정을 보인다. 거절은 걸린 항목의 자리를 말한다.
- 하나씩 부를 때의 판정은 지금과 같다.

## Acceptance

- F1: 증거가 있는 시나리오를 파일에서 지운 저장소에서 같은 번호로 만들면 거절된다. ==**거절에 다음 번호가 있고, 그 번호로 만들면 증거 없는 시나리오로 세어진다.**==
- F1 실패 경로: 둘을 한 번에 만드는데 둘째가 걸리면 첫째만 만들어지고, 거절이 둘째의 자리와 다음 번호를 말한다. 하나를 만들다 거절되면 파일과 기록은 부르기 전과 같다.
- F2: 정상 경로 둘과 실패 경로 하나인 면을 실패 경로가 맨 앞인 목록으로 은퇴하면 셋 다 은퇴된다.
- F2 실패 경로: 같은 면에서 정상 경로 하나를 남기고 은퇴하면, 차례와 관계없이 거절되고 아무것도 은퇴되지 않는다. 면을 통째로 은퇴하는 묶음의 마지막 항목이 없는 번호여도 앞의 항목은 적히지 않는다.

## Questions and assumptions

- 가정: 관문은 이미 만들어 둔 시나리오의 번호를 되짚지 않는다. 이슈는 관문도 말했으나, 있던 기록이 새 위반이 되므로 넣지 않는다.
- 가정: 번호를 다시 쓰게 하는 옵션은 두지 않는다. 번호는 모자라지 않는다.

## Out of scope

- 이미 다른 시나리오의 증거가 붙은 시나리오를 찾아내는 일. 이슈로 남긴다.
- 기록을 canon 서버에 둔 저장소에서 부르는 은퇴 묶음. 서버가 항목을 하나씩 받으므로 지금처럼 차례를 따른다. 이슈로 남긴다.
- 은퇴의 승인 규칙.

Approved: journey 2026-12-28T07:41:12Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAXSFMK20ZRY83YQSE3T2SBB)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXSFMK20ZRY83YQSE3T2SBB) (code tree 2ddf4cdb740d32212b8c84f1bc41e8f6908e040f) (brief sha256:0c0ad5fd131fd4427518d2e48461f8fa102564a95c35765ce6aecf9c2318203d)
