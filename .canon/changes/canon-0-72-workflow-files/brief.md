---
kind: feature
touches: []
---

# 새 워크플로의 증거 스키마를 들여오고, 건너뛸 수 있는 검증 단계를 알려 준다

Source: 이 저장소의 이슈 #482, #479.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "saves a brief, a feature file, a workflow definition or a settings file" ([텍스트와 파일](docs/design/040-server.md#server-texts)) | F1. 워크플로 정의가 이름을 적은 `.canon/` 아래의 증거 스키마도 읽고 저장한다 | 다르다. 정의는 들여오는데 그 스키마를 넣을 길이 없어 잠글 수 없다. 이 문장을 고친다 |
| "A published workflow version cannot change." ([텍스트와 파일](docs/design/040-server.md#server-texts)) | F1. 잠긴 버전이 이름을 적은 스키마도 바뀌지 않는다 | 없음 |
| "It warns (`WORKFLOW_CONDITION_UNCHECKED`) when the step left out has a `verify` or a `role`." ([필요 없는 단계](canon/skills/reference/canon-workflows.md#steps-that-are-not-needed)) | F2. 손으로 건너뛰는 길에도 경고한다 | 조건으로 빠지는 길만 경고하고 있다. 같은 방식으로 더한다 |

## Intent

워크플로의 단계는 증거가 따라야 할 JSON 스키마 파일을 저장소 어디에든 두고 이름을 적을 수 있다. 기록이 서버에 있는 저장소는 정의를 `canon texts put`으로 들여올 수 있지만 스키마는 들여올 수 없어, 그런 워크플로를 새로 잠글 수 없다.

다른 사람이 확인해야 하는 단계를 `skippable: true`로 적으면 누구나 아무 까닭이나 적고 건너뛸 수 있다. `canon workflows check`는 이 말을 하지 않는다.

## Desired outcome

==**서버에 있는 저장소도 `.canon/` 아래의 증거 스키마를 쓰는 새 워크플로를 들여와 잠글 수 있다.**==

- 독립 검증이 있는 단계를 건너뛸 수 있게 적으면 `canon workflows check`가 알려 준다.

## User flow

1. F1 에이전트가 새 워크플로 정의를 `canon texts put`으로 저장한다 → 스키마가 아직 없다는 경고와 다음 명령을 본다 → ==**같은 명령으로 스키마를 저장하고 `canon workflows lock`이 통과한다.**==
2. F2 워크플로를 쓰는 사람이 `canon workflows check`를 부른다 → 건너뛸 수 있는 검증 단계의 경고와 고치는 두 가지 방법을 본다 → 새 버전 파일에서 고친다

## Step detail

User names: `canon texts get`, `canon texts list`, `canon texts put`, `canon workflows lock`, `canon workflows check`, `canon gate check`, `evidence.schema`, `verify.evidence.schema`, `skippable`, `notNeededWhen`, `TEXT_NOT_FOUND`, `TEXT_INVALID`, `WORKFLOW_SCHEMA_REQUIRED`, `WORKFLOW_SKIP_UNCHECKED`

### F1 스키마

- `workflows.root` 아래의 정의가 `evidence.schema`나 `verify.evidence.schema`에 적은 파일 가운데 `.canon/` 아래에 있는 것은 텍스트다. 목록에 나오고, 읽고, 저장할 수 있다. 보통 `.canon/schemas/`에 둔다.
- canon이 스스로 쓰는 자리는 정의가 이름을 적어도 텍스트가 되지 않는다: `.canon/ledger`, `archive`, `changes`, `index`, `specs`, `artifacts`, 어휘 폴더, `.canon/` 바로 아래의 파일 같은 곳이다. 기록을 저장으로 꾸며 넣는 길이 되기 때문이다.
- `.canon/` 밖의 스키마는 코드의 파일이다. `canon texts put`은 폴더에서도 서버에서도 거절하고, 코드와 함께 커밋하라고 말한다.
- 어느 정의도 이름을 적지 않은 경로는 지금처럼 `TEXT_NOT_FOUND`다. 그래서 정의를 먼저 저장한다.
- 스키마 파일이 아직 없는 정의는 저장되고 `WORKFLOW_SCHEMA_REQUIRED`로 경고한다.
- 스키마가 없는 동안 `canon workflows lock`, `canon workflows check`, `canon gate check`가 실패한다.
- 그동안 그 버전과 그 버전을 `extends`한 버전에는 단계도 태그도 기록하지 못한다. 다른 버전은 그대로 기록한다.
- 스키마를 저장하거나 이름을 뺀 정의를 다시 저장하면 끝난다.
- JSON 스키마가 아닌 내용은 `TEXT_INVALID`로 되돌린다.
- ==**잠긴 버전이 이름을 적은 스키마의 바이트는 저장으로 바뀌지 않는다.**== 파일이 없어졌으면 잠근 바이트만 다시 들어간다.

### F2 건너뛸 수 있는 검증 단계

- 대상은 `skippable: true`이고 `verify`가 독립(`independent`의 기본값)인 단계다.
- 경고는 단계 이름과 두 가지 방법을 말한다: `skippable: false`, 또는 그 단계를 대신하는 단계를 적은 `notNeededWhen`.
- 경고일 뿐이라 종료 코드와 잠금 상태는 그대로다.

## Acceptance

- F1: 정의, 스키마 순으로 저장하면 `canon workflows lock`이 통과한다. 폴더에서도 서버에서도 같다.
- F1 실패 경로: 스키마를 먼저 저장하면 `TEXT_NOT_FOUND`이고 파일이 생기지 않는다. 정의를 저장한 뒤 다시 저장하면 통과한다. 잠긴 스키마에 다른 바이트를 저장하면 `TEXT_INVALID`이고 파일은 그대로다. 정의가 기록 파일이나 `.canon/` 밖의 파일을 스키마로 적어도 그 파일은 저장되지 않는다.
- F2: ==**독립 검증이 있고 건너뛸 수 있는 단계마다 `WORKFLOW_SKIP_UNCHECKED` 경고가 하나다.**==
- F2 실패 경로: 건너뛸 수 없거나, 검증이 없거나, `independent: false`인 단계는 경고가 없다. 잠기지 않은 버전이 있으면 경고가 있어도 종료 코드는 전과 같다.

## Questions and assumptions

- 가정: 경고는 정의를 새로 쓰는 사람에게 하는 말이라, 이미 잠긴 버전에도 그대로 보인다. 잠긴 버전은 바꿀 수 없으니 새 버전 파일에서 고친다.

## Out of scope

- 저장으로 텍스트를 지우는 일.
- 건너뛰기 자체를 막거나 까닭을 심사하는 일.

Approved: journey 2026-12-28T17:51:00Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAYWA3NW28KJTZWVPCHTGPWQ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAYWA3NW28KJTZWVPCHTGPWQ) (code tree 159671035886e152912a5bc1fcaa39eeab168775) (brief sha256:419841e1be3af689cfed5f69d3fb33f267be0ed0d0ac0918043bb50c0cdcf7ca)
